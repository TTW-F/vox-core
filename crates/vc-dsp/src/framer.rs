// @rt-hot-path
//! Fixed-size 480-sample frame assembly for arbitrary input block sizes.
//!
//! The resampling wrapper lives in [`crate::resample`] because the rubato
//! resampler allocates internal scratch buffers at construction; per the W1-B
//! discipline, all heap construction is confined to the unmarked modules.

use crate::contract::DSP_FRAME_SAMPLES;

/// Splits arbitrarily sized input blocks into fixed 480-sample frames.
///
/// The pending buffer is a stack-allocated array; pushing and taking frames
/// perform no heap allocation, locking, or logging.
#[derive(Debug)]
pub struct FrameAssembler {
    pending: [f32; DSP_FRAME_SAMPLES],
    filled: usize,
}

impl FrameAssembler {
    /// Empty assembler with an all-zero pending buffer.
    pub const fn new() -> Self {
        Self {
            pending: [0.0; DSP_FRAME_SAMPLES],
            filled: 0,
        }
    }

    /// Buffers as many samples of `chunk` as fit the pending frame.
    ///
    /// Returns the number of samples consumed. The caller drains completed
    /// frames with [`take_frame`](Self::take_frame) before appending the next
    /// block, so no sample is ever dropped.
    pub fn append(&mut self, chunk: &[f32]) -> usize {
        let mut consumed = 0;
        while self.filled < self.pending.len() && consumed < chunk.len() {
            self.pending[self.filled] = chunk[consumed];
            self.filled += 1;
            consumed += 1;
        }
        consumed
    }

    /// Takes the completed frame if the pending buffer holds a full frame.
    pub fn take_frame(&mut self, out: &mut [f32; DSP_FRAME_SAMPLES]) -> bool {
        if self.filled < self.pending.len() {
            return false;
        }
        out.copy_from_slice(&self.pending);
        self.filled = 0;
        true
    }

    /// Number of samples currently buffered, in `[0, 480)`.
    pub fn filled(&self) -> usize {
        self.filled
    }
}

impl Default for FrameAssembler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::FrameAssembler;
    use crate::contract::DSP_FRAME_SAMPLES;

    fn reconstructed(chunk_sizes: &[usize], total: usize) -> Vec<f32> {
        let signal: Vec<f32> = (0..total).map(|i| i as f32 * 0.001).collect();
        let mut assembler = FrameAssembler::new();
        let mut frames: Vec<f32> = Vec::new();
        let mut offset = 0;
        let mut chunk_idx = 0;
        while offset < total {
            let size = chunk_sizes[chunk_idx % chunk_sizes.len()];
            let end = (offset + size).min(total);
            loop {
                let consumed = assembler.append(&signal[offset..end]);
                offset += consumed;
                let mut frame = [0.0; DSP_FRAME_SAMPLES];
                if assembler.take_frame(&mut frame) {
                    frames.extend_from_slice(&frame);
                } else {
                    break;
                }
            }
            chunk_idx += 1;
        }
        frames
    }

    #[test]
    fn arbitrary_chunk_sizes_reconstruct_frames() {
        let total = DSP_FRAME_SAMPLES * 5;
        let frames = reconstructed(&[1, 3, 1000, 47, 480], total);
        let expected: Vec<f32> = (0..total).map(|i| i as f32 * 0.001).collect();
        assert_eq!(frames.len(), expected.len());
        for (got, want) in frames.iter().zip(expected.iter()) {
            assert!((got - want).abs() < 1e-6);
        }
    }

    #[test]
    fn short_input_keeps_remainder() {
        let mut assembler = FrameAssembler::new();
        let consumed = assembler.append(&[0.1; 320]);
        assert_eq!(consumed, 320);
        assert_eq!(assembler.filled(), 320);
        let mut frame = [0.0; DSP_FRAME_SAMPLES];
        assert!(!assembler.take_frame(&mut frame));
    }
}
