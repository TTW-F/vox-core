//! `bench-dsp`: full 48 kHz DSP chain throughput benchmark.
//!
//! Signal: 10 s (or N seconds) of a synthetic voice-like two-tone plus a 50 ms
//! wideband keyboard-noise burst every second. The exact same `DspPipeline`
//! used by the engine is driven for `seconds * 100` 10 ms frames with RNNoise,
//! VAD, gain, walkie-talkie effects and limiter all enabled.

use std::time::Instant;

use vc_dsp::{build_pipeline, DspConfig, DSP_FRAME_SAMPLES};
use vc_protocol::dsp::VadState;

const WARMUP_FRAMES: usize = 20;
const FRAME_BUDGET_US: f64 = 10_000.0;

pub fn run(seconds: u64) -> i32 {
    let seconds = seconds.clamp(1, 60);
    let frame_count = seconds as usize * 100;

    let cfg = DspConfig {
        walkie_talkie_enabled: true,
        ..Default::default()
    };
    let mut pipeline = match build_pipeline(&cfg) {
        Ok(pipeline) => pipeline,
        Err(error) => {
            println!("bench-dsp build failed: {error}");
            return 1;
        }
    };

    let mut input = [0.0f32; DSP_FRAME_SAMPLES];
    let mut output = [0.0f32; DSP_FRAME_SAMPLES];
    let mut times: Vec<u128> = Vec::with_capacity(frame_count);
    let mut noise_state: u32 = 0x1234_5678;
    let mut vad_frames = 0u64;

    for frame_idx in 0..(WARMUP_FRAMES + frame_count) {
        fill_signal(frame_idx, &mut input, &mut noise_state);
        let started = Instant::now();
        let telemetry = pipeline.process_frame(&input, &mut output, &cfg);
        let elapsed = started.elapsed().as_micros();
        if telemetry.vad_state != VadState::Silence {
            vad_frames += 1;
        }
        if frame_idx >= WARMUP_FRAMES {
            times.push(elapsed);
        }
    }

    times.sort_unstable();
    let mean = times.iter().sum::<u128>() as f64 / times.len() as f64;
    let p95 = percentile(&times, 95);
    let p99 = percentile(&times, 99);
    let rtf = mean / FRAME_BUDGET_US;

    println!(
        "bench-dsp frames={} seconds={} mean_us={mean:.2} p95_us={p95:.2} p99_us={p99:.2} rtf={rtf:.4} vad_active_frames={vad_frames}",
        times.len(),
        seconds
    );

    let release = !cfg!(debug_assertions);
    let pass = if release {
        mean < 800.0 && p99 <= 1_500.0 && rtf <= 0.15
    } else {
        p99 < 30_000.0 && rtf < 3.0
    };
    println!(
        "bench-dsp verdict={} thresholds={}",
        if pass { "PASS" } else { "FAIL" },
        if release {
            "mean<0.8ms p99<=1.5ms rtf<=0.15"
        } else {
            "debug loose thresholds"
        }
    );
    if pass {
        0
    } else {
        1
    }
}

fn fill_signal(frame_idx: usize, frame: &mut [f32; DSP_FRAME_SAMPLES], noise_state: &mut u32) {
    let base = frame_idx * DSP_FRAME_SAMPLES;
    for (sample_idx, sample) in frame.iter_mut().enumerate() {
        let t = (base + sample_idx) as f32 / 48_000.0;
        let voice = (t * 220.0 * 2.0 * core::f32::consts::PI).sin() * 0.28
            + (t * 660.0 * 2.0 * core::f32::consts::PI).sin() * 0.12;

        // 50 ms wideband burst once per second, deterministic LCG noise.
        let burst = (frame_idx % 100) < 5;
        let noise = if burst {
            *noise_state = noise_state
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            ((*noise_state >> 8) as f32 / 16_777_215.0 - 0.5) * 0.45
        } else {
            0.0
        };
        *sample = voice + noise;
    }
}

fn percentile(sorted: &[u128], rank: usize) -> f64 {
    let position = (sorted.len() as f64 * rank as f64 / 100.0).ceil() as usize;
    let position = position.max(1).min(sorted.len());
    sorted[position - 1] as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentile_uses_nearest_rank() {
        let values = [1u128, 2, 3, 4, 5];
        assert_eq!(percentile(&values, 50), 3.0);
        assert_eq!(percentile(&values, 95), 5.0);
    }
}
