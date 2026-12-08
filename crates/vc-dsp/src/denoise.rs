//! RNNoise wrapper with strict PCM scale mapping and speech-probability output.
//!
//! This module is unmarked: [`DenoiseState`](nnnoiseless::DenoiseState) owns a
//! large internal RNN/feature state allocated on the heap at construction. The
//! constructed state is reused per frame without further allocation.

use crate::contract::DSP_FRAME_SAMPLES;
use nnnoiseless::DenoiseState;

/// Upper bound of the RNNoise i16-style input range.
pub const I16_SCALE: f32 = 32_768.0;
/// Maximum positive representable i16 value, kept distinct from the scale.
pub const I16_MAX: f32 = 32_767.0;

/// Maps a normalised `[-1.0, 1.0]` sample to RNNoise's `[-32768.0, 32767.0]`
/// f32 i16 scale.
pub fn to_narrowband_scale(x: f32) -> f32 {
    (x * I16_SCALE).clamp(-I16_SCALE, I16_MAX)
}

/// Maps an RNNoise i16-scale sample back to the normalised `[-1.0, 1.0]` range.
pub fn from_narrowband_scale(x: f32) -> f32 {
    (x / I16_SCALE).clamp(-1.0, 1.0)
}

/// Owns the RNNoise state and preallocated conversion scratch buffers.
pub struct DenoiseStage {
    state: Box<DenoiseState<'static>>,
    work_in: [f32; DSP_FRAME_SAMPLES],
    work_out: [f32; DSP_FRAME_SAMPLES],
}

impl DenoiseStage {
    /// Creates the denoiser with the bundled RNNoise model.
    pub fn new() -> Self {
        Self {
            state: DenoiseState::new(),
            work_in: [0.0; DSP_FRAME_SAMPLES],
            work_out: [0.0; DSP_FRAME_SAMPLES],
        }
    }

    /// Processes one 480-sample frame in normalised scale.
    ///
    /// Returns the RNNoise speech probability in `[0.0, 1.0]`, exposed as a
    /// zero-overhead first-pass voice-activity signal for the VAD gate.
    pub fn process(
        &mut self,
        frame: &[f32; DSP_FRAME_SAMPLES],
        output: &mut [f32; DSP_FRAME_SAMPLES],
    ) -> f32 {
        for (sample, work) in frame.iter().zip(self.work_in.iter_mut()) {
            *work = to_narrowband_scale(*sample);
        }
        let speech_prob = self.state.process_frame(&mut self.work_out, &self.work_in);
        for (work, out) in self.work_out.iter().zip(output.iter_mut()) {
            *out = from_narrowband_scale(*work);
        }
        speech_prob
    }
}

impl Default for DenoiseStage {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::DenoiseStage;
    use super::{from_narrowband_scale, to_narrowband_scale, I16_MAX, I16_SCALE};

    #[test]
    fn scale_mapping_clamps_boundaries() {
        assert_eq!(to_narrowband_scale(1.0), I16_MAX);
        assert_eq!(to_narrowband_scale(-1.0), -I16_SCALE);
        assert_eq!(to_narrowband_scale(0.5), 16_384.0);
        assert_eq!(to_narrowband_scale(-0.5), -16_384.0);
        assert_eq!(to_narrowband_scale(2.0), I16_MAX);
        assert_eq!(to_narrowband_scale(-2.0), -I16_SCALE);
    }

    #[test]
    fn scale_roundtrip_is_lossless_to_i16_quantization() {
        let cases = [-0.9, -0.5, -0.125, 0.0, 0.25, 0.6, 0.99];
        for &value in &cases {
            let round = from_narrowband_scale(to_narrowband_scale(value));
            let quantization = 1.0 / I16_SCALE;
            assert!(
                (round - value).abs() <= quantization,
                "value {value} round {round}"
            );
        }
    }

    #[test]
    fn denoiser_runs_one_frame_and_returns_probability() {
        let mut stage = DenoiseStage::new();
        let input = [0.2; 480];
        let mut output = [0.0; 480];
        let prob = stage.process(&input, &mut output);
        assert!((0.0..=1.0).contains(&prob));
        for sample in output {
            assert!((-1.0..=1.0).contains(&sample));
        }
    }
}
