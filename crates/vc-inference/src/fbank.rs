//! Kaldi-compatible 80-bin fbank front end for the FastU2++ ONNX encoder.
//!
//! Mirrors `torchaudio.compliance.kaldi.fbank` with the MeanVC 2 runtime
//! settings: 16 kHz, 25 ms frame, 10 ms shift, snip_edges, dither 0, POVEY
//! window, preemphasis 0.97, 512-point FFT, 80 mel bins, power spectrum and
//! natural-log mel energies. All buffers are preallocated and reused.

use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};

const SAMPLE_RATE: f32 = 16_000.0;
const FRAME_LEN: usize = 400;
const FFT_LEN: usize = 512;
const BINS: usize = FFT_LEN / 2 + 1;
const MEL_BINS: usize = 80;
const MEL_FFT_BINS: usize = FFT_LEN / 2;
const EPSILON: f32 = 1.192_092_9e-7;

/// Precomputed fbank front end.
pub struct Fbank {
    forward: std::sync::Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    mel_banks: Vec<f32>,
    frame: Vec<f32>,
    spectrum: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
}

impl Fbank {
    /// Builds the FFT plan, POVEY window and 80x257 mel matrix once.
    pub fn new() -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let forward = planner.plan_fft_forward(FFT_LEN);
        let window = (0..FRAME_LEN)
            .map(|n| {
                let hann = 0.5
                    - 0.5 * (2.0 * std::f32::consts::PI * n as f32 / (FRAME_LEN - 1) as f32).cos();
                hann.powf(0.85)
            })
            .collect();
        let mel_banks = build_mel_banks();
        let frame = forward.make_input_vec();
        let spectrum = forward.make_output_vec();
        let scratch = forward.make_scratch_vec();
        Self {
            forward,
            window,
            mel_banks,
            frame,
            spectrum,
            scratch,
        }
    }

    /// Computes one 80-bin frame from exactly 400 samples.
    pub fn compute_frame(&mut self, samples: &[f32; FRAME_LEN]) -> [f32; MEL_BINS] {
        let mean = samples.iter().sum::<f32>() / FRAME_LEN as f32;
        let mut previous = 0.0_f32;
        for n in 0..FRAME_LEN {
            let dc = (samples[n] - mean) * 32768.0;
            let emphasized = dc - 0.97 * previous;
            previous = dc;
            self.frame[n] = emphasized * self.window[n];
        }
        for item in &mut self.frame[FRAME_LEN..FFT_LEN] {
            *item = 0.0;
        }
        let _ = self.forward.process_with_scratch(
            &mut self.frame,
            &mut self.spectrum,
            &mut self.scratch,
        );
        let mut mel = [0.0_f32; MEL_BINS];
        for m in 0..MEL_BINS {
            let mut sum = 0.0_f32;
            for k in 0..BINS {
                let c = self.spectrum[k];
                sum += self.mel_banks[m * BINS + k] * (c.re * c.re + c.im * c.im);
            }
            mel[m] = sum.max(EPSILON).ln();
        }
        mel
    }
}

impl Default for Fbank {
    fn default() -> Self {
        Self::new()
    }
}

fn hz_to_mel(freq: f32) -> f32 {
    1127.0 * (1.0 + freq / 700.0).ln()
}

fn build_mel_banks() -> Vec<f32> {
    let nyquist = SAMPLE_RATE * 0.5;
    let low = hz_to_mel(20.0);
    let high = hz_to_mel(nyquist);
    let delta = (high - low) / (MEL_BINS + 1) as f32;
    let fft_bin_width = SAMPLE_RATE / FFT_LEN as f32;
    let mut banks = vec![0.0_f32; MEL_BINS * BINS];
    for m in 0..MEL_BINS {
        let left = low + m as f32 * delta;
        let center = low + (m + 1) as f32 * delta;
        let right = low + (m + 2) as f32 * delta;
        for k in 0..MEL_FFT_BINS {
            let mel = hz_to_mel(k as f32 * fft_bin_width);
            let up = (mel - left) / (center - left);
            let down = (right - mel) / (right - center);
            banks[m * BINS + k] = up.min(down).max(0.0);
        }
    }
    banks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_f32(name: &str) -> Vec<f32> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(name);
        let bytes = std::fs::read(path).expect("fixture must exist");
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect()
    }

    #[test]
    fn matches_torchaudio_kaldi_fbank() {
        let samples = read_f32("fbank_samples.f32");
        let reference = read_f32("fbank_ref.f32");
        let frames = samples.len().saturating_sub(FRAME_LEN) / 160 + 1;
        assert_eq!(reference.len(), frames * MEL_BINS);
        let mut fbank = Fbank::new();
        let mut max_diff = 0.0_f32;
        for frame in 0..frames {
            let mut input = [0.0_f32; FRAME_LEN];
            input.copy_from_slice(&samples[frame * 160..frame * 160 + FRAME_LEN]);
            let got = fbank.compute_frame(&input);
            for m in 0..MEL_BINS {
                max_diff = max_diff.max((got[m] - reference[frame * MEL_BINS + m]).abs());
            }
        }
        println!("[fbank] frames={frames} max_diff={max_diff:.6e}");
        assert!(
            max_diff < 5e-3,
            "fbank must match torchaudio, max diff {max_diff:.6e}"
        );
    }
}
