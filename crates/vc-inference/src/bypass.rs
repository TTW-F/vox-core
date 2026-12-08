//! Zero-cost pass-through converter used when no model is loaded.

use crate::{InferenceError, VoiceConverter, INFER_CHUNK_SAMPLES, INFER_SAMPLE_RATE};

/// Passthrough converter: copies the input chunk straight to the output.
///
/// This is the `ModelKind::Bypass` backend. It performs no DSP, no embedding
/// lookup and no hidden-state bookkeeping; it exists so the control plane can
/// hand a [`VoiceConverter`] trait object to the engine before any ONNX model is
/// committed.
#[derive(Debug, Default)]
pub struct BypassConverter {
    chunks: u64,
}

impl BypassConverter {
    /// Creates a new pass-through converter.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of chunks processed since construction.
    pub fn chunks_processed(&self) -> u64 {
        self.chunks
    }
}

impl VoiceConverter for BypassConverter {
    fn chunk_samples(&self) -> usize {
        INFER_CHUNK_SAMPLES
    }

    fn sample_rate(&self) -> u32 {
        INFER_SAMPLE_RATE
    }

    fn reset_state(&mut self) {
        // Bypass keeps no streaming state; nothing to clear.
    }

    fn set_speaker_embedding(&mut self, _embedding: &[f32]) -> Result<(), InferenceError> {
        // Embeddings are ignored on the bypass path.
        Ok(())
    }

    fn process_chunk(&mut self, input: &[f32], output: &mut [f32]) -> Result<(), InferenceError> {
        let n = input.len().min(output.len());
        if n != INFER_CHUNK_SAMPLES {
            return Err(InferenceError::InvalidInput(
                "bypass expects one 640-sample chunk",
            ));
        }
        output[..n].copy_from_slice(&input[..n]);
        self.chunks = self.chunks.saturating_add(1);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bypass_copies_chunk_verbatim_and_ignores_embedding() {
        let mut conv = BypassConverter::new();
        let input: Vec<f32> = (0..INFER_CHUNK_SAMPLES).map(|i| i as f32 * 0.001).collect();
        let mut output = vec![0.0_f32; INFER_CHUNK_SAMPLES];
        conv.set_speaker_embedding(&[0.5_f32; 64]).unwrap();
        conv.process_chunk(&input, &mut output).unwrap();
        assert_eq!(output, input);
        assert_eq!(conv.chunks_processed(), 1);
        conv.reset_state();
        assert_eq!(conv.chunk_samples(), INFER_CHUNK_SAMPLES);
        assert_eq!(conv.sample_rate(), INFER_SAMPLE_RATE);
    }
}
