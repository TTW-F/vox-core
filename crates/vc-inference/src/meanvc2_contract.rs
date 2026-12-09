//! `VoiceConverter` contract implementation for the MeanVC 2 engine.

use std::time::Instant;

use crate::meanvc2_engine::{MeanVc2OnnxConverter, ANALYSIS, CHUNK, SAMPLE_RATE, SPK_DIM};
use crate::VoiceConverter;

impl VoiceConverter for MeanVc2OnnxConverter {
    fn chunk_samples(&self) -> usize {
        CHUNK
    }

    fn sample_rate(&self) -> u32 {
        SAMPLE_RATE
    }

    fn reset_state(&mut self) {
        self.bn_buf.clear();
        self.samples.clear();
        self.pending_out.clear();
        self.frame_cache.clear();
        self.encoder_cache = None;
        self.att_cache.fill(0.0);
        self.cnn_cache.fill(0.0);
        self.asr_offset = if self.chunk_frames == 12 { 8 } else { 4 };
        self.dit_k = std::array::from_fn(|_| Vec::new());
        self.dit_v = std::array::from_fn(|_| Vec::new());
        self.vc_steps = 0;
        self.vc_offset = 0;
        self.noise_cache = None;
        self.vocoder_cache.fill(0.0);
        self.last_wav = None;
    }

    fn set_speaker_embedding(&mut self, embedding: &[f32]) -> Result<(), String> {
        if embedding.len() != SPK_DIM {
            return Err("MeanVC 2 speaker embedding must be 256 floats".to_string());
        }
        self.spk.copy_from_slice(embedding);
        Ok(())
    }

    fn process_chunk(&mut self, input: &[f32], output: &mut [f32]) -> Result<(), String> {
        if input.len() != CHUNK || output.len() != CHUNK {
            return Err("MeanVC 2 expects 640 samples on both sides".to_string());
        }
        let started = Instant::now();
        self.samples.extend_from_slice(input);
        if self.samples.len() >= ANALYSIS {
            self.process_analysis()?;
        }
        if let Some(chunk) = self.pending_out.pop_front() {
            output.copy_from_slice(&chunk);
        } else {
            output.fill(0.0);
        }
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        self.chunks += 1;
        self.sum_ms += ms;
        self.max_ms = self.max_ms.max(ms as f32);
        Ok(())
    }
}
