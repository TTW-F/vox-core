//! Construction-time wiring for the DSP pipeline.
//!
//! This module is intentionally unmarked. Every heap object the real-time
//! chain reuses per frame — the RNNoise RNN state, the rubato resampler
//! scratch buffers, and the biquad filter coefficients — is created here
//! once, before the audio thread starts calling per-frame methods.

use crate::contract::DspConfig;
use crate::denoise::DenoiseStage;
use crate::effects::{Biquad, Effects};
use crate::error::DspError;
use crate::pipeline::DspPipeline;
use crate::resample::RateConverter;
use crate::rt_guard::RtGainRamp;
use crate::sola::SolaSeam;
use crate::vad_gate::VadGate;

const HPF_FREQ_HZ: f64 = 300.0;
const LPF_FREQ_HZ: f64 = 3_000.0;
const SAMPLE_RATE_HZ: f64 = 48_000.0;
const FILTER_Q: f64 = 1.0 / std::f64::consts::SQRT_2;

/// Builds the full 48 kHz DSP pipeline, allocating every reusable buffer once.
pub fn build_pipeline(_cfg: &DspConfig) -> Result<DspPipeline, DspError> {
    let resample = RateConverter::new()?;
    let effects = build_pipeline_effects();
    Ok(DspPipeline::from_parts(
        DenoiseStage::new(),
        VadGate::new(),
        SolaSeam::new(),
        effects,
        resample,
    ))
}

/// Builds the effect chain alone, used by effect-level unit tests.
pub(crate) fn build_pipeline_effects() -> Effects {
    Effects::from_parts(
        RtGainRamp::from_gain(1.0),
        RtGainRamp::from_gain(1.0),
        high_pass(HPF_FREQ_HZ),
        low_pass(LPF_FREQ_HZ),
    )
}

fn high_pass(freq: f64) -> Biquad {
    let (b0, b1, b2, a1, a2) = rbj_coeffs(freq, FilterKind::HighPass);
    Biquad {
        b0: b0 as f32,
        b1: b1 as f32,
        b2: b2 as f32,
        a1: a1 as f32,
        a2: a2 as f32,
        ..Biquad::settled()
    }
}

fn low_pass(freq: f64) -> Biquad {
    let (b0, b1, b2, a1, a2) = rbj_coeffs(freq, FilterKind::LowPass);
    Biquad {
        b0: b0 as f32,
        b1: b1 as f32,
        b2: b2 as f32,
        a1: a1 as f32,
        a2: a2 as f32,
        ..Biquad::settled()
    }
}

enum FilterKind {
    HighPass,
    LowPass,
}

fn rbj_coeffs(freq: f64, kind: FilterKind) -> (f64, f64, f64, f64, f64) {
    let w0 = 2.0 * std::f64::consts::PI * freq / SAMPLE_RATE_HZ;
    let cos_w0 = w0.cos();
    let sin_w0 = w0.sin();
    let alpha = sin_w0 / (2.0 * FILTER_Q);
    let a0 = 1.0 + alpha;
    let (b0, b1, b2) = match kind {
        FilterKind::HighPass => {
            let b0 = (1.0 + cos_w0) / 2.0;
            let b1 = -(1.0 + cos_w0);
            let b2 = (1.0 + cos_w0) / 2.0;
            (b0, b1, b2)
        }
        FilterKind::LowPass => {
            let b0 = (1.0 - cos_w0) / 2.0;
            let b1 = 1.0 - cos_w0;
            let b2 = (1.0 - cos_w0) / 2.0;
            (b0, b1, b2)
        }
    };
    let a1 = -2.0 * cos_w0;
    let a2 = 1.0 - alpha;
    (b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0)
}
