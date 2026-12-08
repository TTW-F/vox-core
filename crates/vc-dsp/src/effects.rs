// @rt-hot-path
//! Gain ramps, walkie-talkie band (300 Hz - 3000 Hz) biquads, mild soft
//! clipping, and the hard limiter. All filter state is preallocated; the
//! coefficient calculation lives in the unmarked [`crate::construct`] module.

use crate::contract::{DspConfig, DSP_FRAME_SAMPLES};
use crate::rt_guard::RtGainRamp;

/// Hard limiter ceiling applied to every output sample.
pub const LIMIT: f32 = 0.98;

/// Second-order section state, coefficients supplied at construction.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Biquad {
    pub b0: f32,
    pub b1: f32,
    pub b2: f32,
    pub a1: f32,
    pub a2: f32,
    pub x1: f32,
    pub x2: f32,
    pub y1: f32,
    pub y2: f32,
}

impl Biquad {
    /// Setted zero state; coefficients are filled by the construction module.
    pub(crate) const fn settled() -> Self {
        Self {
            b0: 0.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// Preallocated effect chain state.
pub struct Effects {
    input: RtGainRamp,
    output: RtGainRamp,
    hpf: Biquad,
    lpf: Biquad,
    walkie_enabled: bool,
    last_rms: f32,
}

impl Effects {
    /// Wires preallocated ramps and filter sections.
    pub(crate) fn from_parts(
        input: RtGainRamp,
        output: RtGainRamp,
        hpf: Biquad,
        lpf: Biquad,
    ) -> Self {
        Self {
            input,
            output,
            hpf,
            lpf,
            walkie_enabled: false,
            last_rms: 0.0,
        }
    }

    /// Applies input gain, optional walkie band, soft clip, output gain, and
    /// the hard limiter to one frame. Returns the post-limiting RMS.
    pub fn process(&mut self, frame: &mut [f32; DSP_FRAME_SAMPLES], cfg: &DspConfig) -> f32 {
        let in_target = db_to_linear(cfg.input_gain_db);
        let out_target = db_to_linear(cfg.output_gain_db);
        self.input.retarget(in_target, DSP_FRAME_SAMPLES);
        self.output.retarget(out_target, DSP_FRAME_SAMPLES);
        self.walkie_enabled = cfg.walkie_talkie_enabled;

        let mut sum = 0.0;
        for sample in frame.iter_mut() {
            let mut x = *sample * self.input.next_gain();
            if self.walkie_enabled {
                x = self.hpf.process(x);
                x = self.lpf.process(x);
            }
            x = soft_clip(x);
            x *= self.output.next_gain();
            x = x.clamp(-LIMIT, LIMIT);
            *sample = x;
            sum += x * x;
        }

        self.last_rms = (sum / DSP_FRAME_SAMPLES as f32).sqrt();
        self.last_rms
    }

    /// RMS of the most recent processed frame.
    pub fn last_rms(&self) -> f32 {
        self.last_rms
    }
}

fn db_to_linear(db: f32) -> f32 {
    10.0f32.powf(db / 20.0)
}

/// Mild soft knee: samples above 0.85 are compressed, not hard cut.
fn soft_clip(x: f32) -> f32 {
    let knee = 0.85;
    if x.abs() <= knee {
        x
    } else {
        knee + (x.abs() - knee) * 0.45 * x.signum()
    }
}

#[cfg(test)]
mod tests {
    use super::{db_to_linear, LIMIT};
    use crate::construct::build_pipeline_effects;
    use crate::contract::{DspConfig, DSP_FRAME_SAMPLES};

    fn tone(level: f32) -> [f32; DSP_FRAME_SAMPLES] {
        [level; DSP_FRAME_SAMPLES]
    }

    #[test]
    fn db_gain_mapping() {
        assert!((db_to_linear(0.0) - 1.0).abs() < 1e-6);
        assert!((db_to_linear(20.0) - 10.0).abs() < 1e-4);
        assert!((db_to_linear(-20.0) - 0.1).abs() < 1e-5);
    }

    #[test]
    fn limiter_clamps_to_ceiling() {
        let mut effects = build_pipeline_effects();
        let cfg = DspConfig {
            input_gain_db: 30.0,
            ..Default::default()
        };
        let mut frame = tone(0.5);
        let _ = effects.process(&mut frame, &cfg);
        for &sample in &frame {
            assert!((-LIMIT..=LIMIT).contains(&sample), "sample {sample}");
        }
    }

    #[test]
    fn unity_gain_preserves_level_below_knee() {
        let mut effects = build_pipeline_effects();
        let cfg = DspConfig::default();
        let mut frame = tone(0.4);
        let rms = effects.process(&mut frame, &cfg);
        assert!((rms - 0.4).abs() < 1e-4, "rms {rms}");
        for &sample in &frame {
            assert!((sample - 0.4).abs() < 1e-4);
        }
    }

    #[test]
    fn walkie_band_runs_without_panic_and_state_is_stable() {
        let mut effects = build_pipeline_effects();
        let cfg = DspConfig {
            walkie_talkie_enabled: true,
            ..Default::default()
        };
        let mut frame = [0.0; DSP_FRAME_SAMPLES];
        for (i, sample) in frame.iter_mut().enumerate() {
            *sample = (i as f32 * 0.02).sin() * 0.3;
        }
        for _ in 0..3 {
            let _ = effects.process(&mut frame, &cfg);
        }
        for &sample in &frame {
            assert!(sample.is_finite());
            assert!((-LIMIT..=LIMIT).contains(&sample));
        }
    }
}
