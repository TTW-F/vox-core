//! Pulse injector and loopback envelope detector threads for `bench-loopback`.
//!
//! Kept out of `bench_loopback.rs` so the HIL orchestration file stays under the
//! 450-line source ceiling; both threads are bench-only and never touch the
//! runtime hot path.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rtrb::{Consumer, Producer};
use vc_audio_io::RtCounters;

use super::{
    DEAD_ZONE, DETECT_THRESHOLD, PULSE_AMPLITUDE, PULSE_FRAMES, PULSE_INTERVAL_BLOCKS,
    PULSE_SAMPLES,
};

pub fn spawn_pulse_injector(
    mut tx: Producer<f32>,
    pulses: usize,
    speech_probe: bool,
    gate: Arc<AtomicBool>,
    log: Arc<Mutex<Vec<Instant>>>,
    counters: Arc<RtCounters>,
) -> std::io::Result<JoinHandle<()>> {
    thread::Builder::new()
        .name("bench-pulse".to_string())
        .spawn(move || {
            let blocks = pulses * PULSE_INTERVAL_BLOCKS + PULSE_INTERVAL_BLOCKS;
            let mut next = Instant::now();
            let mut pulse_block = 0usize;
            let mut started = false;
            loop {
                let block_start = next;
                let active = gate.load(Ordering::Relaxed);
                if active {
                    started = true;
                }
                let mut samples = [0.0f32; 480];
                let block_index = pulse_block;
                if active {
                    pulse_block += 1;
                }
                if started && active {
                    let frame_in_pulse = block_index % PULSE_INTERVAL_BLOCKS;
                    let pulse_index = block_index / PULSE_INTERVAL_BLOCKS;
                    if pulse_index < pulses {
                        if speech_probe && frame_in_pulse < PULSE_FRAMES {
                            for (i, sample) in samples.iter_mut().enumerate() {
                                *sample = speech_pulse_sample(frame_in_pulse * 480 + i);
                            }
                        } else if !speech_probe && frame_in_pulse == 0 {
                            for (i, sample) in samples.iter_mut().take(240).enumerate() {
                                let t = i as f32 / 48_000.0;
                                *sample =
                                    (t * 1_000.0 * core::f32::consts::TAU).sin() * PULSE_AMPLITUDE;
                            }
                        }
                        if frame_in_pulse == 0 {
                            if let Ok(mut log) = log.lock() {
                                log.push(block_start);
                            }
                        }
                    }
                }
                let mut dropped = 0u64;
                for &sample in &samples {
                    if tx.push(sample).is_err() {
                        dropped += 1;
                    }
                }
                if dropped > 0 {
                    counters.add_overruns(dropped);
                }
                if started && pulse_block >= blocks {
                    break;
                }
                next += Duration::from_millis(10);
                let now = Instant::now();
                if next < now {
                    // Do not burst-catch-up after a scheduler oversleep: a
                    // catch-up burst overflows the render ring and inflates
                    // loopback latency. Drop the missed slot and continue.
                    next = now + Duration::from_millis(10);
                }
                thread::sleep(next - now);
            }
        })
}

/// One sample of the embedded 200 ms speech probe, normalised to i16 full
/// scale and scaled by `PULSE_AMPLITUDE`.
pub(crate) fn speech_pulse_sample(position: usize) -> f32 {
    const RAW: &[u8] = include_bytes!("assets/speech_probe.raw");
    if position >= PULSE_SAMPLES || RAW.len() < 2 {
        return 0.0;
    }
    let offset = position.saturating_mul(2);
    if offset + 2 > RAW.len() {
        return 0.0;
    }
    let sample = i16::from_le_bytes([RAW[offset], RAW[offset + 1]]);
    sample as f32 / 32_768.0 * PULSE_AMPLITUDE
}
pub fn spawn_envelope_detector(
    mut rx: Consumer<f32>,
    stop: Arc<AtomicBool>,
    log: Arc<Mutex<Vec<Instant>>>,
    max_amplitude: Arc<Mutex<f32>>,
) -> std::io::Result<JoinHandle<()>> {
    thread::Builder::new()
        .name("bench-loopback-detect".to_string())
        .spawn(move || {
            let mut last_trigger = Instant::now()
                .checked_sub(DEAD_ZONE)
                .unwrap_or_else(Instant::now);
            while !stop.load(Ordering::Relaxed) {
                match rx.pop() {
                    Ok(sample) => {
                        let now = Instant::now();
                        let amplitude = sample.abs();
                        if let Ok(mut max) = max_amplitude.lock() {
                            if amplitude > *max {
                                *max = amplitude;
                            }
                        }
                        if amplitude > DETECT_THRESHOLD
                            && now.duration_since(last_trigger) >= DEAD_ZONE
                        {
                            last_trigger = now;
                            if let Ok(mut log) = log.lock() {
                                log.push(now);
                            }
                        }
                    }
                    Err(_) => thread::sleep(Duration::from_micros(200)),
                }
            }
        })
}
