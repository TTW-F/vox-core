// @rt-hot-path
//! Four-thread lock-free engine pipeline.
//!
//! Thread 1 (WASAPI capture worker, owned by `vc-audio-io`) feeds
//! [`run_pre_dsp`]; thread 2 assembles 10 ms frames, runs RNNoise/VAD/pre-roll,
//! downsamples to 16 kHz and feeds [`run_ai`]; thread 3 runs the ONNX converter
//! and upsamples it back to 48 kHz; thread 4 ([`run_post`]) applies the output
//! limiter and fills the WASAPI render ring. Threads communicate only through
//! `rtrb` SPSC rings and relaxed atomics. No heap allocation, locks, formatting
//! or printing happens in this file before the test module.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use rtrb::{Consumer, Producer};
use vc_audio_io::RtCounters;
use vc_dsp::{
    DspConfig, DspPipeline, FrameAssembler, RateConverter, DSP_FRAME_SAMPLES, INFER_CHUNK_SAMPLES,
    PREROLL_FRAMES_48K,
};
#[cfg(test)]
use vc_dsp::{SOLA_MAX_LAG_SAMPLES_16K, SOLA_OVERLAP_SAMPLES_16K};
use vc_protocol::dsp::VadState;
use vc_protocol::inference::VoiceConverter;

/// 160-sample (10 ms @ 16 kHz) overlap smoother, retained for the offline
/// regression tests. The shipped MeanVC2 path must not run a second SOLA pass:
/// its vocoder already overlap-adds each chunk, and windowing the same seam
/// twice audibly warbles the voice.
#[cfg(test)]
pub struct Sola16k {
    history: [f32; SOLA_OVERLAP_SAMPLES_16K],
    primed: bool,
}

#[cfg(test)]
impl Sola16k {
    /// Empty smoother; the first chunk passes through untouched.
    pub const fn new() -> Self {
        Self {
            history: [0.0; SOLA_OVERLAP_SAMPLES_16K],
            primed: false,
        }
    }

    /// Cross-fades the previous tail into this chunk and returns the chosen lag.
    pub fn process(&mut self, chunk: &mut [f32; INFER_CHUNK_SAMPLES]) -> usize {
        if !self.primed {
            let start = INFER_CHUNK_SAMPLES - SOLA_OVERLAP_SAMPLES_16K;
            self.history.copy_from_slice(&chunk[start..]);
            self.primed = true;
            return 0;
        }

        let mut best_lag = 0usize;
        let mut best_corr = f32::MIN;
        for lag in 0..=SOLA_MAX_LAG_SAMPLES_16K {
            let mut corr = 0.0f32;
            for i in 0..SOLA_OVERLAP_SAMPLES_16K {
                corr += self.history[i] * chunk[lag + i];
            }
            if corr > best_corr {
                best_corr = corr;
                best_lag = lag;
            }
        }

        for (i, &hist) in self.history.iter().enumerate() {
            let t = i as f32 / SOLA_OVERLAP_SAMPLES_16K as f32;
            let win = 0.5 - 0.5 * (core::f32::consts::PI * t).cos();
            let idx = best_lag + i;
            chunk[idx] = chunk[idx] * win + hist * (1.0 - win);
        }
        let start = INFER_CHUNK_SAMPLES - SOLA_OVERLAP_SAMPLES_16K;
        self.history.copy_from_slice(&chunk[start..]);
        best_lag
    }
}

#[cfg(test)]
impl Default for Sola16k {
    fn default() -> Self {
        Self::new()
    }
}

fn push_samples(producer: &mut Producer<f32>, samples: &[f32], counters: &RtCounters) {
    let mut dropped = 0u64;
    for &sample in samples {
        if producer.push(sample).is_err() {
            dropped += 1;
        }
    }
    if dropped > 0 {
        counters.add_overruns(dropped);
    }
}

fn downsample_480_to_160(
    resampler: &mut RateConverter,
    input: &[f32; DSP_FRAME_SAMPLES],
    output: &mut [f32; 160],
) -> bool {
    resampler.downsample_frame(input, output).is_ok()
}

/// Borrowed state for thread 2 (pre-DSP).
pub struct PreDspContext<'a> {
    /// Capture-side SPSC consumer.
    pub capture: &'a mut Consumer<f32>,
    /// Optional 16 kHz inference producer; `None` selects bypass routing.
    pub ai_tx: &'a mut Option<Producer<f32>>,
    /// 48 kHz post-DSP producer.
    pub post_tx: &'a mut Producer<f32>,
    /// Preallocated DSP chain.
    pub dsp: &'a mut DspPipeline,
    /// Runtime DSP configuration.
    pub cfg: &'a DspConfig,
    /// Cross-thread stop flag.
    pub stop: &'a AtomicBool,
    /// Latched fault flag.
    pub fault: &'a AtomicBool,
    /// Pipeline xrun counters.
    pub counters: &'a RtCounters,
    /// Count of 640-sample chunks sent to inference.
    pub sent_chunks: &'a AtomicU32,
}

/// Thread 2: capture ring -> 480-frame DSP -> pre-roll -> 16 kHz AI ring.
///
/// When `ai_tx` is `None` the processed 48 kHz frames go straight to the post
/// ring (pure DSP / Bypass mode, no inference latency).
pub fn run_pre_dsp(ctx: PreDspContext<'_>) {
    let PreDspContext {
        capture,
        ai_tx,
        post_tx,
        dsp,
        cfg,
        stop,
        fault,
        counters,
        sent_chunks,
    } = ctx;
    let mut assembler = FrameAssembler::new();
    let mut frame = [0.0f32; DSP_FRAME_SAMPLES];
    let mut out = [0.0f32; DSP_FRAME_SAMPLES];
    let mut low = [0.0f32; 160];
    let mut pre_frame = [0.0f32; DSP_FRAME_SAMPLES];
    let mut pre_low = [[0.0f32; 160]; PREROLL_FRAMES_48K];
    let mut preroll = [0.0f32; PREROLL_FRAMES_48K * DSP_FRAME_SAMPLES];
    let mut chunk = [0.0f32; INFER_CHUNK_SAMPLES];
    let mut chunk_fill = 0usize;
    let mut was_sleeping = true;

    while !stop.load(Ordering::Relaxed) {
        let mut progressed = false;
        while let Ok(sample) = capture.pop() {
            progressed = true;
            let value = sample;
            loop {
                let consumed = assembler.append(core::slice::from_ref(&value));
                if consumed == 1 {
                    break;
                }
                if !assembler.take_frame(&mut frame) {
                    break;
                }

                let telemetry = dsp.process_frame(&frame, &mut out, cfg);
                if let Some(tx) = ai_tx {
                    let was = was_sleeping;
                    was_sleeping = telemetry.ai_sleeping;

                    if was && telemetry.vad_state == VadState::Speech {
                        let n = dsp.drain_preroll(&mut preroll);
                        let start = n.saturating_sub(3 * DSP_FRAME_SAMPLES);
                        for i in 0..PREROLL_FRAMES_48K.saturating_sub(1) {
                            let offset = start + i * DSP_FRAME_SAMPLES;
                            if offset + DSP_FRAME_SAMPLES <= n {
                                pre_frame
                                    .copy_from_slice(&preroll[offset..offset + DSP_FRAME_SAMPLES]);
                                if !downsample_480_to_160(
                                    dsp.resampler(),
                                    &pre_frame,
                                    &mut pre_low[i],
                                ) {
                                    fault.store(true, Ordering::Relaxed);
                                    return;
                                }
                            } else {
                                pre_low[i] = [0.0; 160];
                            }
                            chunk[i * 160..(i + 1) * 160].copy_from_slice(&pre_low[i]);
                        }
                        if !downsample_480_to_160(dsp.resampler(), &out, &mut low) {
                            fault.store(true, Ordering::Relaxed);
                            return;
                        }
                        chunk[480..640].copy_from_slice(&low);
                        push_samples(tx, &chunk, counters);
                        sent_chunks.fetch_add(1, Ordering::Relaxed);
                        chunk_fill = 0;
                    } else if telemetry.vad_state != VadState::Silence {
                        if !downsample_480_to_160(dsp.resampler(), &out, &mut low) {
                            fault.store(true, Ordering::Relaxed);
                            return;
                        }
                        chunk[chunk_fill..chunk_fill + 160].copy_from_slice(&low);
                        chunk_fill += 160;
                        if chunk_fill == INFER_CHUNK_SAMPLES {
                            push_samples(tx, &chunk, counters);
                            sent_chunks.fetch_add(1, Ordering::Relaxed);
                            chunk_fill = 0;
                        }
                    } else {
                        // VAD silence: keep the AI converter's timeline fed with
                        // zeros at the same 160-sample/10 ms cadence as speech.
                        // The converter emits silence into the real post ring, so
                        // natural pauses do not starve the render ring or
                        // desynchronise the 120 ms analysis window.
                        chunk[chunk_fill..chunk_fill + 160].fill(0.0);
                        chunk_fill += 160;
                        if chunk_fill == INFER_CHUNK_SAMPLES {
                            push_samples(tx, &chunk, counters);
                            sent_chunks.fetch_add(1, Ordering::Relaxed);
                            chunk_fill = 0;
                        }
                    }
                } else {
                    push_samples(post_tx, &out, counters);
                    sent_chunks.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        if !progressed {
            std::thread::yield_now();
        }
    }
}

/// Borrowed state for thread 3 (AI inference).
pub struct AiContext<'a> {
    /// 16 kHz SPSC consumer.
    pub ai_rx: &'a mut Consumer<f32>,
    /// 48 kHz post-DSP producer.
    pub post_tx: &'a mut Producer<f32>,
    /// Loaded converter (Bypass or ONNX).
    pub converter: &'a mut dyn VoiceConverter,
    /// 16 kHz -> 48 kHz resampler.
    pub resampler: &'a mut RateConverter,
    /// Cross-thread stop flag.
    pub stop: &'a AtomicBool,
    /// Latched fault flag.
    pub fault: &'a AtomicBool,
    /// Pipeline xrun counters.
    pub counters: &'a RtCounters,
    /// Count of completed inference chunks.
    pub infer_chunks: &'a AtomicU32,
    /// Runtime bypass flag sampled per chunk.
    pub bypass: &'a AtomicBool,
}

/// Thread 3: 16 kHz AI ring -> converter -> 48 kHz post ring.
pub fn run_ai(ctx: AiContext<'_>) {
    let AiContext {
        ai_rx,
        post_tx,
        converter,
        resampler,
        stop,
        fault,
        counters,
        infer_chunks,
        bypass,
    } = ctx;
    let mut pending = [0.0f32; INFER_CHUNK_SAMPLES];
    let mut fill = 0usize;
    let mut output = [0.0f32; INFER_CHUNK_SAMPLES];
    let mut low = [0.0f32; 160];
    let mut high = [0.0f32; DSP_FRAME_SAMPLES];
    let mut was_bypass = bypass.load(Ordering::Relaxed);

    while !stop.load(Ordering::Relaxed) {
        match ai_rx.pop() {
            Ok(sample) => {
                pending[fill] = sample;
                fill += 1;
                if fill < INFER_CHUNK_SAMPLES {
                    continue;
                }
                if converter.process_chunk(&pending, &mut output).is_err() {
                    fault.store(true, Ordering::Relaxed);
                    return;
                }
                let bypass_now = bypass.load(Ordering::Relaxed);
                if bypass_now != was_bypass {
                    // One 40 ms equal-power-ish fade between the vocoder and
                    // the dry input so toggling the master switch never clicks.
                    for (i, sample) in output.iter_mut().enumerate() {
                        let t = i as f32 / INFER_CHUNK_SAMPLES as f32;
                        *sample = if bypass_now {
                            *sample * (1.0 - t) + pending[i] * t
                        } else {
                            pending[i] * (1.0 - t) + *sample * t
                        };
                    }
                    was_bypass = bypass_now;
                } else if bypass_now {
                    output.copy_from_slice(&pending);
                }
                // MeanVC2 already overlap-adds its vocoder seam; a second SOLA
                // pass would window the same 10 ms twice and warble the voice.
                infer_chunks.fetch_add(1, Ordering::Relaxed);
                for block in 0..(INFER_CHUNK_SAMPLES / 160) {
                    low.copy_from_slice(&output[block * 160..(block + 1) * 160]);
                    if resampler.upsample_frame(&low, &mut high).is_err() {
                        fault.store(true, Ordering::Relaxed);
                        return;
                    }
                    push_samples(post_tx, &high, counters);
                }
                fill = 0;
            }
            Err(_) => std::thread::yield_now(),
        }
    }
}

/// Thread 4: post ring -> soft limiter -> WASAPI render ring.
///
/// The limiter is sample-wise, so a sample is forwarded as soon as it is popped;
/// no additional 480-sample frame buffering is introduced on the output side.
pub fn run_post(
    post_rx: &mut Consumer<f32>,
    render_tx: &mut Producer<f32>,
    stop: &AtomicBool,
    counters: &RtCounters,
) {
    while !stop.load(Ordering::Relaxed) {
        match post_rx.pop() {
            Ok(sample) => {
                let limited = sample.clamp(-0.98, 0.98);
                if render_tx.push(limited).is_err() {
                    counters.add_overruns(1);
                }
            }
            Err(_) => std::thread::yield_now(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sola_first_chunk_passes_through() {
        let mut sola = Sola16k::new();
        let mut chunk = [0.5f32; INFER_CHUNK_SAMPLES];
        let lag = sola.process(&mut chunk);
        assert_eq!(lag, 0);
        for &sample in &chunk {
            assert!((sample - 0.5).abs() < 1e-6);
        }
    }

    #[test]
    fn sola_crossfades_seam_and_keeps_history() {
        let mut sola = Sola16k::new();
        let mut first = [1.0f32; INFER_CHUNK_SAMPLES];
        sola.process(&mut first);
        let mut second = [-1.0f32; INFER_CHUNK_SAMPLES];
        let lag = sola.process(&mut second);
        assert!(lag <= SOLA_MAX_LAG_SAMPLES_16K);
        assert!(second[lag] > 0.9, "seam should start from previous tail");
        assert!((second[INFER_CHUNK_SAMPLES - 1] + 1.0).abs() < 1e-6);
    }

    #[test]
    fn bypass_pre_dsp_forwards_a_pulse_to_post() {
        let (mut cap_tx, mut cap_rx) = rtrb::RingBuffer::<f32>::new(4800);
        let (mut post_tx, mut post_rx) = rtrb::RingBuffer::<f32>::new(4800);
        let cfg = DspConfig {
            denoise_enabled: false,
            vad_enabled: false,
            ..Default::default()
        };
        let mut dsp = vc_dsp::build_pipeline(&cfg).expect("pipeline");
        let stop = AtomicBool::new(false);
        let fault = AtomicBool::new(false);
        let counters = RtCounters::new();
        let sent = AtomicU32::new(0);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let mut ai_tx = None;
                run_pre_dsp(PreDspContext {
                    capture: &mut cap_rx,
                    ai_tx: &mut ai_tx,
                    post_tx: &mut post_tx,
                    dsp: &mut dsp,
                    cfg: &cfg,
                    stop: &stop,
                    fault: &fault,
                    counters: &counters,
                    sent_chunks: &sent,
                });
            });
            for i in 0..481 {
                let value = if (40..80).contains(&i) { 0.4 } else { 0.0 };
                cap_tx.push(value).expect("push capture");
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            stop.store(true, Ordering::Relaxed);
        });
        let mut peak = 0.0f32;
        while let Ok(sample) = post_rx.pop() {
            peak = peak.max(sample.abs());
        }
        assert!(peak > 0.1, "pulse was lost in the bypass pipeline: {peak}");
    }
}
