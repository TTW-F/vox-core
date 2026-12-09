//! Pure-Rust inverse STFT for the Vocos head output.
//!
//! The ONNX Vocos graph stops at `real/imag`; this module applies the exact
//! `torch.istft(..., center=True)` reconstruction: inverse real FFT, periodic
//! Hann synthesis window, overlap-add, window-square envelope normalisation and
//! centre trim. It is allocation-free after construction and is used from the
//! single inference thread.

use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner};

/// Vocos head geometry (16 kHz, 40 ms window, 10 ms hop).
pub const N_FFT: usize = 640;
pub const HOP: usize = 160;
pub const BINS: usize = N_FFT / 2 + 1;

/// Streaming ISTFT state with preallocated scratch buffers.
pub struct Istft {
    inverse: std::sync::Arc<dyn ComplexToReal<f32>>,
    window: Vec<f32>,
    spectrum: Vec<Complex<f32>>,
    time: Vec<f32>,
    scratch: Vec<Complex<f32>>,
    ola: Vec<f32>,
    envelope: Vec<f32>,
}

impl Istft {
    /// Builds the planner and all buffers once.
    pub fn new() -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let inverse = planner.plan_fft_inverse(N_FFT);
        let window = (0..N_FFT)
            .map(|n| {
                let phase = 2.0 * std::f32::consts::PI * n as f32 / N_FFT as f32;
                0.5 - 0.5 * phase.cos()
            })
            .collect();
        let spectrum = inverse.make_input_vec();
        let time = inverse.make_output_vec();
        let scratch = inverse.make_scratch_vec();
        let max_frames = 16;
        let max_len = (max_frames - 1) * HOP + N_FFT;
        Self {
            inverse,
            window,
            spectrum,
            time,
            scratch,
            ola: vec![0.0; max_len],
            envelope: vec![0.0; max_len],
        }
    }

    /// Reconstructs `frames` mel frames from channel-major `real`/`imag`.
    ///
    /// Input layout is `[BINS, frames]`; output is `[(frames - 1) * HOP]`.
    pub fn process(
        &mut self,
        real: &[f32],
        imag: &[f32],
        frames: usize,
        output: &mut [f32],
    ) -> Result<(), String> {
        if frames < 2 {
            return Err("ISTFT needs at least two frames".to_string());
        }
        let ola_len = (frames - 1) * HOP + N_FFT;
        if real.len() < BINS * frames || imag.len() < BINS * frames {
            return Err("ISTFT spectrum is shorter than BINS * frames".to_string());
        }
        if output.len() != (frames - 1) * HOP {
            return Err("ISTFT output length mismatch".to_string());
        }
        if ola_len > self.ola.len() {
            return Err("ISTFT frame count exceeds preallocated scratch".to_string());
        }

        self.ola[..ola_len].fill(0.0);
        self.envelope[..ola_len].fill(0.0);
        for frame in 0..frames {
            for bin in 0..BINS {
                let imaginary = if bin == 0 || bin == BINS - 1 {
                    0.0
                } else {
                    imag[bin * frames + frame]
                };
                self.spectrum[bin] = Complex::new(real[bin * frames + frame], imaginary);
            }
            self.inverse
                .process_with_scratch(&mut self.spectrum, &mut self.time, &mut self.scratch)
                .map_err(|e| e.to_string())?;
            let offset = frame * HOP;
            for n in 0..N_FFT {
                let w = self.window[n];
                // torch.istft applies the 1/N normalisation internally; realfft's
                // inverse returns the unnormalised sum, so divide it back out.
                self.ola[offset + n] += self.time[n] / N_FFT as f32 * w;
                self.envelope[offset + n] += w * w;
            }
        }
        let trim = N_FFT / 2;
        for n in 0..(frames - 1) * HOP {
            let env = self.envelope[trim + n];
            output[n] = if env > 1e-10 {
                self.ola[trim + n] / env
            } else {
                0.0
            };
        }
        Ok(())
    }
}

impl Default for Istft {
    fn default() -> Self {
        Self::new()
    }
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
    fn matches_torch_istft_center_true() {
        let real = read_f32("istft_real.f32");
        let imag = read_f32("istft_imag.f32");
        let reference = read_f32("istft_ref_wav.f32");
        let frames = 6;
        let mut output = vec![0.0_f32; (frames - 1) * HOP];
        let mut istft = Istft::new();
        istft
            .process(&real, &imag, frames, &mut output)
            .expect("ISTFT must run");
        let max_diff = output
            .iter()
            .zip(reference.iter())
            .fold(0.0_f32, |m, (a, b)| m.max((a - b).abs()));
        println!("[istft] frames={frames} max_diff={max_diff:.6e}");
        println!("[istft] got={:?}", &output[..5]);
        println!("[istft] ref={:?}", &reference[..5]);
        assert!(
            max_diff < 1e-4,
            "Rust ISTFT must match torch.istft, max diff {max_diff:.6e}"
        );
    }
}
