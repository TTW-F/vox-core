//! Denoise backend wrapper: official DeepFilterNet3 by default, with the
//! vendored RNNoise 0.2 engine as an explicit fallback.
//!
//! Construction is the only place that may allocate; [`DenoiseStage::process`]
//! is allocation-free from this crate's perspective and never panics.

use crate::dfn3::Dfn3Stage;
use crate::error::DspError;
#[cfg(feature = "rnnoise-fallback")]
use crate::rnnoise_ffi::RnnoiseState;
use crate::DSP_FRAME_SAMPLES;

/// Upper bound of the RNNoise i16-style input range.
pub const I16_SCALE: f32 = 32_768.0;
/// Maximum positive representable i16 value, kept distinct from the scale.
pub const I16_MAX: f32 = 32_767.0;

/// Selects the denoise implementation used by [`DenoiseStage`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DenoiseBackend {
    /// Zero-latency pass-through, no model state allocated.
    Off,
    /// Official DeepFilterNet3 v0.5.6 (default; 30 ms algorithm delay).
    #[default]
    DeepFilterNet3,
    /// RNNoise 0.2 fallback (20 ms algorithm delay, 48 kHz / 480 samples).
    RnnoiseV2,
}

/// Maps a normalised `[-1.0, 1.0]` sample to RNNoise's `[-32768.0, 32767.0]`
/// f32 i16 scale.
pub fn to_narrowband_scale(x: f32) -> f32 {
    (x * I16_SCALE).clamp(-I16_SCALE, I16_MAX)
}

/// Maps an RNNoise i16-scale sample back to the normalised `[-1.0, 1.0]` range.
pub fn from_narrowband_scale(x: f32) -> f32 {
    (x / I16_SCALE).clamp(-1.0, 1.0)
}

/// Owns the selected denoiser and preallocated conversion scratch buffers.
pub struct DenoiseStage {
    backend: DenoiseBackend,
    dfn3: Option<Dfn3Stage>,
    #[cfg(feature = "rnnoise-fallback")]
    rnnoise: Option<RnnoiseState>,
    work_in: [f32; DSP_FRAME_SAMPLES],
    work_out: [f32; DSP_FRAME_SAMPLES],
}

impl DenoiseStage {
    /// Creates the default DeepFilterNet3 denoiser.
    ///
    /// If DFN3 initialization fails (missing/corrupt model), this logs a
    /// warning and returns an RNNoise 0.2 fallback stage. If both fail, it
    /// returns a pass-through stage instead of panicking. Production
    /// construction uses [`try_new`](Self::try_new) to surface the error.
    pub fn new() -> Self {
        Self::try_new().unwrap_or_else(|err| {
            eprintln!("warning: denoise initialization failed ({err}); using pass-through");
            Self::bypass()
        })
    }

    /// Creates the default DeepFilterNet3 denoiser, reporting failures to the
    /// caller after attempting the RNNoise fallback.
    pub fn try_new() -> Result<Self, DspError> {
        Self::with_backend(DenoiseBackend::DeepFilterNet3)
    }

    /// Creates a denoiser for the requested backend.
    ///
    /// `DeepFilterNet3` automatically falls back to `RnnoiseV2` on model
    /// initialization failure; it never panics. `RnnoiseV2` is available when
    /// the `rnnoise-fallback` feature is enabled (it is on by default).
    pub fn with_backend(backend: DenoiseBackend) -> Result<Self, DspError> {
        match backend {
            DenoiseBackend::Off => Ok(Self::bypass()),
            DenoiseBackend::DeepFilterNet3 => match Dfn3Stage::try_new() {
                Ok(stage) => Ok(Self {
                    backend: DenoiseBackend::DeepFilterNet3,
                    dfn3: Some(stage),
                    #[cfg(feature = "rnnoise-fallback")]
                    rnnoise: None,
                    work_in: [0.0; DSP_FRAME_SAMPLES],
                    work_out: [0.0; DSP_FRAME_SAMPLES],
                }),
                Err(err) => {
                    eprintln!(
                        "warning: DeepFilterNet3 init failed ({err}); falling back to RNNoise 0.2"
                    );
                    Self::rnnoise_with_context(err)
                }
            },
            DenoiseBackend::RnnoiseV2 => Self::rnnoise_with_context(DspError::DenoiseInit(
                "RNNoise 0.2 backend requested".to_string(),
            )),
        }
    }

    #[cfg(feature = "rnnoise-fallback")]
    fn rnnoise_with_context(context: DspError) -> Result<Self, DspError> {
        match RnnoiseState::try_new() {
            Ok(state) => Ok(Self {
                backend: DenoiseBackend::RnnoiseV2,
                dfn3: None,
                rnnoise: Some(state),
                work_in: [0.0; DSP_FRAME_SAMPLES],
                work_out: [0.0; DSP_FRAME_SAMPLES],
            }),
            Err(err) => Err(DspError::DenoiseInit(format!(
                "{context}; RNNoise 0.2 fallback failed: {err}"
            ))),
        }
    }

    #[cfg(not(feature = "rnnoise-fallback"))]
    fn rnnoise_with_context(context: DspError) -> Result<Self, DspError> {
        Err(DspError::DenoiseInit(format!(
            "{context}; RNNoise 0.2 fallback feature is disabled"
        )))
    }

    fn bypass() -> Self {
        Self {
            backend: DenoiseBackend::Off,
            dfn3: None,
            #[cfg(feature = "rnnoise-fallback")]
            rnnoise: None,
            work_in: [0.0; DSP_FRAME_SAMPLES],
            work_out: [0.0; DSP_FRAME_SAMPLES],
        }
    }

    /// The effective backend after fallback resolution.
    pub fn backend(&self) -> DenoiseBackend {
        self.backend
    }

    /// Processes one 480-sample frame in normalised scale.
    ///
    /// Returns a speech probability-like signal in `[0.0, 1.0]`: DFN3's local
    /// SNR mapped to `[0,1]`, or RNNoise's VAD probability in fallback.
    pub fn process(
        &mut self,
        frame: &[f32; DSP_FRAME_SAMPLES],
        output: &mut [f32; DSP_FRAME_SAMPLES],
    ) -> f32 {
        if let Some(stage) = self.dfn3.as_mut() {
            return stage.process(frame, output);
        }

        #[cfg(feature = "rnnoise-fallback")]
        if let Some(state) = self.rnnoise.as_mut() {
            for (sample, work) in frame.iter().zip(self.work_in.iter_mut()) {
                *work = to_narrowband_scale(*sample);
            }
            let speech_prob = state.process(&self.work_in, &mut self.work_out);
            for (work, out) in self.work_out.iter().zip(output.iter_mut()) {
                *out = from_narrowband_scale(*work);
            }
            return speech_prob;
        }

        output.copy_from_slice(frame);
        0.0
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
    use super::{from_narrowband_scale, to_narrowband_scale, DenoiseBackend, I16_MAX, I16_SCALE};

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
        let mut stage = DenoiseStage::try_new().expect("denoise engine");
        assert_eq!(stage.backend(), DenoiseBackend::DeepFilterNet3);
        let input = [0.2; 480];
        let mut output = [0.0; 480];
        let prob = stage.process(&input, &mut output);
        assert!((0.0..=1.0).contains(&prob));
        for sample in output {
            assert!((-1.0..=1.0).contains(&sample));
        }
    }

    #[test]
    fn off_backend_is_bit_exact_pass_through() {
        let mut stage = DenoiseStage::with_backend(DenoiseBackend::Off).expect("off stage");
        let input = [0.123; 480];
        let mut output = [0.0; 480];
        let prob = stage.process(&input, &mut output);
        assert_eq!(prob, 0.0);
        assert_eq!(output, input);
    }

    #[test]
    #[cfg(feature = "rnnoise-fallback")]
    fn rnnoise_fallback_runs_one_frame() {
        let mut stage = DenoiseStage::with_backend(DenoiseBackend::RnnoiseV2).expect("rnnoise");
        assert_eq!(stage.backend(), DenoiseBackend::RnnoiseV2);
        let input = [0.2; 480];
        let mut output = [0.0; 480];
        let prob = stage.process(&input, &mut output);
        assert!((0.0..=1.0).contains(&prob));
    }
}
