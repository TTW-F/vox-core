// @rt-hot-path
//! The assembled 48 kHz DSP pipeline: denoise -> VAD gate -> effects -> SOLA.
//!
//! All reusable state is constructed by [`crate::construct::build_pipeline`];
//! the per-frame path performs stack arithmetic only.

use std::time::Instant;

use crate::denoise::DenoiseStage;
use crate::effects::Effects;
use crate::resample::RateConverter;
use crate::vad_gate::{VadGate, PREROLL_SAMPLES};
use crate::{DspConfig, DspTelemetry, DSP_FRAME_SAMPLES};

/// Owns every preallocated DSP stage and the frame/telemetry counters.
pub struct DspPipeline {
    denoise: DenoiseStage,
    gate: VadGate,
    effects: Effects,
    resample: RateConverter,
    frames: u64,
    last_us: u64,
}

impl DspPipeline {
    /// Wires stages from their preallocated parts (construction module only).
    pub(crate) fn from_parts(
        denoise: DenoiseStage,
        gate: VadGate,
        effects: Effects,
        resample: RateConverter,
    ) -> Self {
        Self {
            denoise,
            gate,
            effects,
            resample,
            frames: 0,
            last_us: 0,
        }
    }

    /// Processes one 480-sample frame and returns per-frame telemetry.
    pub fn process_frame(
        &mut self,
        input: &[f32; DSP_FRAME_SAMPLES],
        output: &mut [f32; DSP_FRAME_SAMPLES],
        cfg: &DspConfig,
    ) -> DspTelemetry {
        let start = Instant::now();
        self.gate.set_hangover_ms(cfg.vad_hangover_ms);
        self.gate.set_prob_threshold(cfg.vad_prob_threshold);

        let speech_prob = if cfg.denoise_enabled {
            self.denoise.process(input, output)
        } else {
            output.copy_from_slice(input);
            0.0
        };

        let gate = self.gate.process(output, speech_prob, cfg.vad_enabled);
        let _ = self.effects.process(output, cfg);

        let mut sum = 0.0;
        for &sample in output.iter() {
            sum += sample * sample;
        }
        let rms = (sum / DSP_FRAME_SAMPLES as f32).sqrt();

        self.frames += 1;
        self.last_us = start.elapsed().as_micros() as u64;

        DspTelemetry {
            rms_level: rms,
            vad_probability: speech_prob,
            vad_state: gate.state,
            ai_sleeping: gate.sleeping,
            frames_processed: self.frames,
            last_frame_us: self.last_us,
        }
    }

    /// Drains the buffered pre-roll after a speech onset.
    pub fn drain_preroll(&mut self, out: &mut [f32; PREROLL_SAMPLES]) -> usize {
        self.gate.drain_preroll(out)
    }

    /// True when the gate has settled back to silence after hangover.
    pub fn is_sleeping(&self) -> bool {
        self.gate.is_sleeping()
    }

    /// Access to the 48 kHz <-> 16 kHz resampling wrapper for the inference lane.
    pub fn resampler(&mut self) -> &mut RateConverter {
        &mut self.resample
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construct::build_pipeline;
    use crate::DspConfig;

    fn synthetic(frame_idx: usize, sample_idx: usize) -> f32 {
        let t = (frame_idx * DSP_FRAME_SAMPLES + sample_idx) as f32 / 48_000.0;
        (t * 220.0 * 2.0 * core::f32::consts::PI).sin() * 0.3
            + (t * 660.0 * 2.0 * core::f32::consts::PI).sin() * 0.15
    }

    #[test]
    fn pipeline_processes_frames_and_reports_telemetry() {
        let mut pipeline = build_pipeline(&DspConfig::default()).expect("pipeline");
        let cfg = DspConfig::default();
        let mut input = [0.0; DSP_FRAME_SAMPLES];
        let mut output = [0.0; DSP_FRAME_SAMPLES];

        for i in 0..3 {
            for (idx, sample) in input.iter_mut().enumerate() {
                *sample = synthetic(i, idx);
            }
            let telemetry = pipeline.process_frame(&input, &mut output, &cfg);
            assert_eq!(telemetry.frames_processed, i as u64 + 1);
            assert!(telemetry.rms_level >= 0.0);
            assert!(telemetry.last_frame_us > 0);
            for &sample in &output {
                assert!(sample.is_finite());
                assert!((-0.98..=0.98).contains(&sample));
            }
        }
    }

    #[test]
    fn denoise_off_dsp_is_sample_exact_across_frame_boundaries() {
        // Continuous 48 kHz audio must not be cross-faded at every 10 ms frame
        // boundary: that repeats 2.5 ms of history and is heard as a vocoder.
        let cfg = DspConfig {
            denoise_enabled: false,
            vad_enabled: false,
            ..Default::default()
        };
        let mut pipeline = build_pipeline(&cfg).expect("pipeline");
        let mut input = [0.0; DSP_FRAME_SAMPLES];
        let mut output = [0.0; DSP_FRAME_SAMPLES];

        for frame_idx in 0..24 {
            for (sample_idx, sample) in input.iter_mut().enumerate() {
                let index = frame_idx * DSP_FRAME_SAMPLES + sample_idx;
                let t = index as f32 / 48_000.0;
                *sample = (t * 220.0 * 2.0 * core::f32::consts::PI).sin() * 0.3;
            }
            let _ = pipeline.process_frame(&input, &mut output, &cfg);
            for (got, want) in output.iter().zip(input.iter()) {
                assert!(
                    (got - want).abs() < 1.0e-6,
                    "frame {frame_idx} altered a continuous sample: {got} != {want}"
                );
            }
        }
    }

    #[test]
    fn vad_gate_does_not_alter_passthrough_audio() {
        // The gate only steers inference sleep and pre-roll; it must never
        // mute, gate or otherwise reshape the 48 kHz passthrough waveform.
        let cfg = DspConfig {
            denoise_enabled: false,
            vad_enabled: true,
            ..Default::default()
        };
        let mut pipeline = build_pipeline(&cfg).expect("pipeline");
        let mut input = [0.0; DSP_FRAME_SAMPLES];
        let mut output = [0.0; DSP_FRAME_SAMPLES];

        for frame_idx in 0..24 {
            for (sample_idx, sample) in input.iter_mut().enumerate() {
                let index = frame_idx * DSP_FRAME_SAMPLES + sample_idx;
                let t = index as f32 / 48_000.0;
                *sample = (t * 220.0 * 2.0 * core::f32::consts::PI).sin() * 0.3;
            }
            let _ = pipeline.process_frame(&input, &mut output, &cfg);
            for (got, want) in output.iter().zip(input.iter()) {
                assert!(
                    (got - want).abs() < 1.0e-6,
                    "frame {frame_idx} altered a continuous sample: {got} != {want}"
                );
            }
        }
    }

    #[test]
    fn silent_input_sleeps_after_hangover() {
        let mut pipeline = build_pipeline(&DspConfig::default()).expect("pipeline");
        let cfg = DspConfig::default();
        let input = [0.0; DSP_FRAME_SAMPLES];
        let mut output = [0.0; DSP_FRAME_SAMPLES];

        // First frames are silence: gate should report Silence and sleep.
        let telemetry = pipeline.process_frame(&input, &mut output, &cfg);
        assert_eq!(telemetry.vad_state, crate::VadState::Silence);
        assert!(pipeline.is_sleeping());
    }

    #[test]
    fn ten_second_offline_benchmark_reports_latency_and_rtf() {
        let mut pipeline = build_pipeline(&DspConfig::default()).expect("pipeline");
        // Worst-case chain: RNNoise + VAD + walkie band + limiter all enabled.
        let cfg = DspConfig {
            walkie_talkie_enabled: true,
            ..Default::default()
        };
        let warmup = 20;
        let frame_count = 1000;
        let mut times: Vec<u128> = Vec::with_capacity(frame_count);
        let mut input = [0.0; DSP_FRAME_SAMPLES];
        let mut output = [0.0; DSP_FRAME_SAMPLES];

        for frame_idx in 0..(warmup + frame_count) {
            for (sample_idx, sample) in input.iter_mut().enumerate() {
                *sample = synthetic(frame_idx, sample_idx);
            }
            let started = Instant::now();
            let _ = pipeline.process_frame(&input, &mut output, &cfg);
            let elapsed = started.elapsed().as_micros();
            if frame_idx >= warmup {
                times.push(elapsed);
            }
        }

        times.sort();
        let n = times.len();
        let mean = times.iter().sum::<u128>() as f64 / n as f64;
        let p95 = percentile(&times, 95);
        let p99 = percentile(&times, 99);
        const FRAME_BUDGET_US: f64 = 10_000.0;
        let rtf = mean / FRAME_BUDGET_US;

        println!(
            "dsp_bench frames={n} mean_us={mean:.2} p95_us={p95:.2} p99_us={p99:.2} rtf={rtf:.4}"
        );

        if cfg!(debug_assertions) {
            // Debug builds are far slower; the gate only compiles/tests in
            // debug, so keep these thresholds loose. Release thresholds are
            // enforced by the separate release benchmark run.
            assert!(p99 < 30_000.0, "debug P99 {p99} us exceeds loose budget");
            assert!(rtf < 3.0, "debug RTF {rtf} exceeds loose budget");
        } else {
            assert!(p99 <= 1_500.0, "release P99 {p99} us > 1500");
            assert!(rtf <= 0.15, "release RTF {rtf} > 0.15");
        }
    }

    fn percentile(sorted: &[u128], rank: usize) -> f64 {
        let position = (sorted.len() as f64 * rank as f64 / 100.0).ceil() as usize;
        let position = position.max(1).min(sorted.len());
        sorted[position - 1] as f64
    }
}
