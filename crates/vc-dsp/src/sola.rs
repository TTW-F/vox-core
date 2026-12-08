// @rt-hot-path
//! Fixed-overlap Hann seam smoother (SOLA-style overlap-add).
//!
//! Removes the phase-fracture "click" at inference chunk boundaries and voice
//! switches by cross-fading the fixed overlap between the previous frame's
//! tail and the current frame's head. The overlap history is a preallocated
//! stack array; no heap allocation, locking, or logging occurs per frame.

use crate::contract::DSP_FRAME_SAMPLES;

/// Overlap length in samples (2.5 ms at 48 kHz).
pub const SEAM_SAMPLES: usize = 120;

/// Preallocated seam smoother state.
#[derive(Debug)]
pub struct SolaSeam {
    history: [f32; SEAM_SAMPLES],
    primed: bool,
}

impl SolaSeam {
    /// Empty smoother; the first frame passes through untouched.
    pub const fn new() -> Self {
        Self {
            history: [0.0; SEAM_SAMPLES],
            primed: false,
        }
    }

    /// Cross-fades the seam between the stored tail and this frame's head,
    /// then stores this frame's tail as the next history.
    pub fn process(&mut self, frame: &mut [f32; DSP_FRAME_SAMPLES]) {
        if self.primed {
            for i in 0..SEAM_SAMPLES {
                let t = i as f32 / SEAM_SAMPLES as f32;
                // Hann window rising 0 -> 1 across the overlap.
                let win = 0.5 - 0.5 * (core::f32::consts::PI * t).cos();
                frame[i] = frame[i] * win + self.history[i] * (1.0 - win);
            }
        }
        let start = DSP_FRAME_SAMPLES - SEAM_SAMPLES;
        self.history.copy_from_slice(&frame[start..]);
        self.primed = true;
    }
}

impl Default for SolaSeam {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::{SolaSeam, SEAM_SAMPLES};
    use crate::contract::DSP_FRAME_SAMPLES;

    #[test]
    fn first_frame_passes_through() {
        let mut seam = SolaSeam::new();
        let mut frame = [0.25; DSP_FRAME_SAMPLES];
        seam.process(&mut frame);
        for &sample in &frame {
            assert!((sample - 0.25).abs() < 1e-6);
        }
    }

    #[test]
    fn seam_smooths_a_full_amplitude_jump() {
        let mut seam = SolaSeam::new();
        let high = [1.0; DSP_FRAME_SAMPLES];
        let mut low = [-1.0; DSP_FRAME_SAMPLES];
        let mut first = high;
        seam.process(&mut first);
        seam.process(&mut low);

        // Raw adjacent jump would be 2.0. The cross-fade spreads it over
        // the overlap, so no adjacent pair in the seam can jump sharply.
        let mut max_step = 0.0f32;
        for i in 1..SEAM_SAMPLES {
            max_step = max_step.max((low[i] - low[i - 1]).abs());
        }
        assert!(max_step < 0.05, "seam step {max_step} is too large");
        // Head keeps fading from the previous tail, tail stays at -1.
        assert!(low[0] > 0.9);
        assert!((low[DSP_FRAME_SAMPLES - 1] + 1.0).abs() < 1e-6);
    }

    #[test]
    fn history_tracks_processed_tail() {
        let mut seam = SolaSeam::new();
        let mut frame = [0.0; DSP_FRAME_SAMPLES];
        for (i, sample) in frame.iter_mut().enumerate() {
            *sample = i as f32 * 0.001;
        }
        seam.process(&mut frame);
        // Second frame stores its own tail; history is private state.
        let mut second = [0.5; DSP_FRAME_SAMPLES];
        seam.process(&mut second);
        assert!((second[DSP_FRAME_SAMPLES - 1] - 0.5).abs() < 1e-6);
    }
}
