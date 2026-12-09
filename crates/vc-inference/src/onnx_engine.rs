//! ONNX Runtime streaming converter (CPU path by default).
//!
//! The session, all input/output/hidden-state buffers and the speaker embedding are
//! preallocated at construction. Per-chunk work copies caller slices into those fixed
//! buffers, runs one inference, and copies the output back; no model objects or
//! buffers are created inside the chunk loop.
//!
//! Execution Provider policy: this default path registers no EP at all, and the
//! session builder additionally disables inheritance of environment EPs. ONNX
//! Runtime then falls back to its built-in CPU Execution Provider only. CUDA,
//! TensorRT, ROCm and every other dGPU provider are never referenced, compiled
//! against, or initialized here; the optional `GpuPreferred` DirectML path is a
//! separate construction branch.

use std::path::Path;
use std::sync::OnceLock;
use std::time::Instant;

use ort::environment::Environment;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::TensorRef;

use crate::affinity::{self, AffinityDiagnostics};
use crate::error::InferenceError;
use crate::{VoiceConverter, EMBEDDING_DIM, INFER_CHUNK_SAMPLES, INFER_SAMPLE_RATE, STATE_LEN};

/// Construction options for [`OnnxStreamingConverter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConverterOptions {
    /// Hard cap on ORT worker threads (clamped to 1..=2 in Wave 1).
    pub max_threads: usize,
    /// Pin the inference worker thread to efficiency-core heuristic candidates.
    pub pin_efficiency_cores: bool,
}

impl Default for ConverterOptions {
    fn default() -> Self {
        Self {
            max_threads: 2,
            pin_efficiency_cores: true,
        }
    }
}

/// Rolling inference statistics, mirroring the frozen `InferenceMetrics` contract.
///
/// Wave 1 reports the observed maximum as the p99 approximation; a true
/// percentile reservoir lands with the M2 telemetry work.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InferenceStats {
    /// Chunk duration in milliseconds.
    pub chunk_ms: f32,
    /// Mean inference time per chunk, in milliseconds.
    pub avg_infer_ms: f32,
    /// 99th-percentile inference time approximation, in milliseconds.
    pub p99_infer_ms: f32,
    /// Real-time factor: inference time / chunk duration.
    pub rtf: f32,
    /// Chunks processed since construction.
    pub chunks_processed: u64,
}

static ENV_LOCK: OnceLock<Result<Environment, String>> = OnceLock::new();

/// Returns the process-wide ORT environment, building it once.
///
/// ORT allows only one environment per process; tests and converters share the
/// cached clone. The environment registers no execution provider.
pub(crate) fn shared_env() -> Result<Environment, InferenceError> {
    let entry = ENV_LOCK.get_or_init(|| {
        ort::init()
            .with_name("vox-core-w1c-inference")
            .with_telemetry(false)
            .build()
            .map_err(|e| e.to_string())
    });
    entry.clone().map_err(InferenceError::EnvInit)
}

/// Streaming ONNX converter over a committed CPU session.
pub struct OnnxStreamingConverter {
    session: Session,
    env: Environment,
    diagnostics: Option<AffinityDiagnostics>,
    audio_in: Vec<f32>,
    spk_in: Vec<f32>,
    state_in: Vec<f32>,
    state_out: Vec<f32>,
    chunks: u64,
    sum_ms: f64,
    max_ms: f32,
    threads: usize,
}

impl OnnxStreamingConverter {
    /// Loads a streaming ONNX model from `model_path` and preallocates all buffers.
    ///
    /// The model I/O contract (shared with `gen_synthetic_stream_onnx.py`) is:
    ///
    /// | Direction | Name | Shape |
    /// | --- | --- | --- |
    /// | Input | `audio` | `[1, 640]` f32 |
    /// | Input | `spk` | `[1, 64]` f32 |
    /// | Input | `state_in` | `[1, 128]` f32 |
    /// | Output | `audio_out` | `[1, 640]` f32 |
    /// | Output | `state_out` | `[1, 128]` f32 |
    pub fn new(model_path: &Path, options: &ConverterOptions) -> Result<Self, InferenceError> {
        if !model_path.exists() {
            return Err(InferenceError::ModelMissing(
                model_path.display().to_string(),
            ));
        }
        let env = shared_env()?;
        let threads = options.max_threads.clamp(1, 2);

        let mut builder = Session::builder(&env)?
            .with_intra_threads(threads)
            .map_err(|e| InferenceError::Ort(e.to_string()))?
            .with_inter_threads(1)
            .map_err(|e| InferenceError::Ort(e.to_string()))?
            .with_optimization_level(GraphOptimizationLevel::All)
            .map_err(|e| InferenceError::Ort(e.to_string()))?
            .with_memory_pattern(true)
            .map_err(|e| InferenceError::Ort(e.to_string()))?
            // Do not inherit any EP registered on the environment; CPU EP only.
            .with_no_environment_execution_providers()
            .map_err(|e| InferenceError::Ort(e.to_string()))?;

        let session = builder.commit_from_file(model_path)?;

        let diagnostics = if options.pin_efficiency_cores {
            Some(affinity::pin_inference_thread(threads)?)
        } else {
            None
        };

        Ok(Self {
            session,
            env,
            diagnostics,
            audio_in: vec![0.0_f32; INFER_CHUNK_SAMPLES],
            spk_in: vec![0.0_f32; EMBEDDING_DIM],
            state_in: vec![0.0_f32; STATE_LEN],
            state_out: vec![0.0_f32; STATE_LEN],
            chunks: 0,
            sum_ms: 0.0,
            max_ms: 0.0,
            threads,
        })
    }

    /// Auditable affinity diagnostics, when pinning was requested.
    pub fn affinity(&self) -> Option<&AffinityDiagnostics> {
        self.diagnostics.as_ref()
    }

    /// ORT worker thread count configured for this session.
    pub fn threads(&self) -> usize {
        self.threads
    }

    /// Number of execution providers registered on the environment. The default
    /// CPU path requires this to be zero; ONNX Runtime then falls back to the
    /// built-in CPU EP, and no dGPU provider is dispatched.
    pub fn registered_provider_count(&self) -> usize {
        self.env.execution_providers().len()
    }

    /// Rolling statistics since construction.
    pub fn stats(&self) -> InferenceStats {
        let avg_ms = if self.chunks > 0 {
            (self.sum_ms / self.chunks as f64) as f32
        } else {
            0.0
        };
        InferenceStats {
            chunk_ms: (INFER_CHUNK_SAMPLES as f32) * 1000.0 / INFER_SAMPLE_RATE as f32,
            avg_infer_ms: avg_ms,
            p99_infer_ms: self.max_ms,
            rtf: avg_ms / 40.0,
            chunks_processed: self.chunks,
        }
    }
}

impl OnnxStreamingConverter {
    fn set_speaker_embedding_inner(&mut self, embedding: &[f32]) -> Result<(), InferenceError> {
        if embedding.len() != EMBEDDING_DIM {
            return Err(InferenceError::InvalidInput(
                "speaker embedding width must be 64",
            ));
        }
        self.spk_in.copy_from_slice(embedding);
        Ok(())
    }

    fn process_chunk_inner(
        &mut self,
        input: &[f32],
        output: &mut [f32],
    ) -> Result<(), InferenceError> {
        if input.len() != INFER_CHUNK_SAMPLES || output.len() != INFER_CHUNK_SAMPLES {
            return Err(InferenceError::InvalidInput(
                "converter expects one 640-sample chunk on both sides",
            ));
        }

        let started = Instant::now();
        self.audio_in.copy_from_slice(input);
        // Loop the previous hidden-state output back into this chunk's state input.
        self.state_in.copy_from_slice(&self.state_out);

        let audio =
            TensorRef::from_array_view(([1usize, INFER_CHUNK_SAMPLES], self.audio_in.as_slice()))?;
        let spk = TensorRef::from_array_view(([1usize, EMBEDDING_DIM], self.spk_in.as_slice()))?;
        let state = TensorRef::from_array_view(([1usize, STATE_LEN], self.state_in.as_slice()))?;

        let outputs = self.session.run(ort::inputs![
            "audio" => audio,
            "spk" => spk,
            "state_in" => state,
        ])?;

        let audio_out = outputs
            .get("audio_out")
            .ok_or(InferenceError::InvalidInput(
                "model missing `audio_out` output",
            ))?;
        let (_, audio_data) = audio_out.try_extract_tensor::<f32>()?;
        let copy = audio_data.len().min(output.len());
        output[..copy].copy_from_slice(&audio_data[..copy]);

        let state_out = outputs
            .get("state_out")
            .ok_or(InferenceError::InvalidInput(
                "model missing `state_out` output",
            ))?;
        let (_, state_data) = state_out.try_extract_tensor::<f32>()?;
        let state_copy = state_data.len().min(self.state_out.len());
        self.state_out[..state_copy].copy_from_slice(&state_data[..state_copy]);

        let ms = started.elapsed().as_secs_f64() * 1000.0;
        self.chunks = self.chunks.saturating_add(1);
        self.sum_ms += ms;
        self.max_ms = self.max_ms.max(ms as f32);
        Ok(())
    }
}

impl VoiceConverter for OnnxStreamingConverter {
    fn chunk_samples(&self) -> usize {
        INFER_CHUNK_SAMPLES
    }

    fn sample_rate(&self) -> u32 {
        INFER_SAMPLE_RATE
    }

    fn reset_state(&mut self) {
        self.state_in.fill(0.0);
        self.state_out.fill(0.0);
    }

    fn set_speaker_embedding(&mut self, embedding: &[f32]) -> Result<(), String> {
        self.set_speaker_embedding_inner(embedding)
            .map_err(|error| error.to_string())
    }

    fn process_chunk(&mut self, input: &[f32], output: &mut [f32]) -> Result<(), String> {
        self.process_chunk_inner(input, output)
            .map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn test_model_path() -> PathBuf {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        base.join("../../bench/reports/synthetic_stream.onnx")
    }

    #[test]
    fn bypass_is_used_for_zero_cost_path() {
        // Covered in `bypass` module; here we only assert option defaults stay cheap.
        let opts = ConverterOptions::default();
        assert_eq!(opts.max_threads, 2);
        assert!(opts.pin_efficiency_cores);
    }

    #[test]
    fn onnx_streaming_runs_200_chunks_and_ten_hot_swaps() {
        let path = test_model_path();
        if !path.exists() {
            println!(
                "[skip] synthetic ONNX model absent at {}; generate it with models/scripts/gen_synthetic_stream_onnx.py",
                path.display()
            );
            return;
        }

        let opts = ConverterOptions::default();
        let mut conv = OnnxStreamingConverter::new(&path, &opts).expect("session must commit");
        assert_eq!(conv.threads(), 2);
        assert_eq!(
            conv.registered_provider_count(),
            0,
            "CPU-only path must register no CUDA / DirectML / dGPU provider"
        );

        let mut output = vec![0.0_f32; INFER_CHUNK_SAMPLES];
        // Warm-up: ORT first-run graph compilation and allocator settling.
        for _ in 0..5 {
            let input = vec![0.1_f32; INFER_CHUNK_SAMPLES];
            conv.process_chunk(&input, &mut output)
                .expect("warm-up chunk must succeed");
        }

        let mut times = Vec::with_capacity(200);
        for i in 0..200u32 {
            let input: Vec<f32> = (0..INFER_CHUNK_SAMPLES)
                .map(|j| ((i as usize * 640 + j) as f32).sin() * 0.2)
                .collect();
            let started = Instant::now();
            conv.process_chunk(&input, &mut output)
                .expect("streaming chunk must succeed");
            times.push(started.elapsed().as_secs_f64() * 1000.0);
        }

        let mut swap_times = Vec::with_capacity(10);
        for k in 0..10u32 {
            let embedding: Vec<f32> = (0..EMBEDDING_DIM)
                .map(|j| (k as usize * 64 + j) as f32 * 0.01)
                .collect();
            let started = Instant::now();
            conv.set_speaker_embedding(&embedding)
                .expect("embedding swap must succeed");
            swap_times.push(started.elapsed().as_secs_f64() * 1000.0);
        }

        times.sort_by(|a, b| a.partial_cmp(b).expect("finite timing"));
        let mean = times.iter().sum::<f64>() / times.len() as f64;
        let p99_idx = ((times.len() as f64) * 0.99).floor() as usize;
        let p99 = times[p99_idx.min(times.len() - 1)];
        let swap_max = swap_times.iter().fold(0.0_f64, |a, b| a.max(*b));

        assert!(
            swap_max < 50.0,
            "speaker hot swap must stay under 50 ms, measured {swap_max:.3} ms"
        );
        assert_eq!(conv.stats().chunks_processed, 205);
        assert_eq!(output.len(), INFER_CHUNK_SAMPLES);

        println!(
            "[ort] chunks=200 mean={mean:.3}ms p99={p99:.3}ms swap_max={swap_max:.3}ms output_len={}",
            output.len()
        );
        if let Some(diag) = conv.affinity() {
            println!(
                "[ort-affinity] logical={} pinned={:?} mask=0x{:x} previous=0x{:x} applied={} heuristic={}",
                diag.logical_processors,
                diag.pinned_indices,
                diag.affinity_mask,
                diag.previous_mask,
                diag.applied,
                diag.heuristic
            );
        }
    }
}
