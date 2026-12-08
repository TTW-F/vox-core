//! `bench-loopback` and `devices`: real WASAPI render + loopback HIL probe.
//!
//! The measured path is a real `rtrb -> DspPipeline -> rtrb -> Render` chain:
//! a 5 ms 1 kHz pulse is injected at the DSP entry, the same render endpoint is
//! opened for shared-mode render, and its WASAPI loopback capture view detects
//! the pulse arrival. The report separates `render_period_ms` from
//! `loopback_period_ms` and subtracts half a loopback period to estimate the
//! net in-engine latency.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use rtrb::RingBuffer;
use vc_audio_io::stream;
use vc_audio_io::{
    device, AudioEndpointInfo, EndpointFlow, RtCounters, RB_CAP_TO_DSP_SAMPLES,
    RB_INFER_TO_OUT_SAMPLES,
};
use vc_dsp::{build_pipeline, DspConfig, RateConverter, RB_DSP_TO_INFER_SAMPLES};
use vc_inference::{ConverterOptions, OnnxStreamingConverter};

use crate::pipeline::{run_ai, run_post, run_pre_dsp, AiContext, PreDspContext, Sola16k};

const PULSE_AMPLITUDE: f32 = 0.4;
const PULSE_SAMPLES: usize = 240; // 5 ms @ 48 kHz
const PULSE_INTERVAL_BLOCKS: usize = 25; // 250 ms of 10 ms blocks
const DEAD_ZONE: Duration = Duration::from_millis(120);
const DETECT_THRESHOLD: f32 = 0.02;

pub fn run(device_substr: Option<&str>, pulses: usize, ai_model: Option<&str>) -> i32 {
    let pulses = pulses.clamp(1, 100);
    let ai_model = ai_model.map(str::to_string);
    let endpoints = match device::enumerate_active() {
        Ok(list) => list,
        Err(error) => {
            println!("bench-loopback enumeration failed: {error}");
            return 1;
        }
    };
    let renders: Vec<AudioEndpointInfo> = endpoints
        .iter()
        .filter(|endpoint| endpoint.flow == EndpointFlow::Render)
        .cloned()
        .collect();
    if renders.is_empty() {
        println!("bench-loopback no active render endpoint");
        return 1;
    }

    let render = if let Some(pattern) = device_substr {
        let hits = device::find_by_name_substring(&renders, pattern);
        match hits.first() {
            Some(endpoint) => (*endpoint).clone(),
            None => {
                println!("bench-loopback no render endpoint matched `{pattern}`");
                return 1;
            }
        }
    } else {
        let preferred = renders
            .iter()
            .find(|endpoint| endpoint.is_default)
            .or_else(|| {
                renders
                    .iter()
                    .find(|endpoint| endpoint.name.to_lowercase().contains("voicemeeter input"))
            })
            .or_else(|| {
                renders
                    .iter()
                    .find(|endpoint| endpoint.name.to_lowercase().contains("input"))
            })
            .unwrap_or(&renders[0]);
        preferred.clone()
    };

    let cfg = DspConfig {
        denoise_enabled: true,
        ..Default::default()
    };
    let mut dsp = match build_pipeline(&cfg) {
        Ok(pipeline) => pipeline,
        Err(error) => {
            println!("bench-loopback DSP build failed: {error}");
            return 1;
        }
    };

    let loopback_view = device::loopback_view(std::slice::from_ref(&render));
    let loopback_info = match loopback_view.into_iter().next() {
        Some(info) => info,
        None => {
            println!("bench-loopback could not build a loopback view");
            return 1;
        }
    };
    let mut loopback_handle = match stream::open(loopback_info) {
        Ok(handle) => handle,
        Err(error) => {
            println!("bench-loopback loopback open failed: {error}");
            return 1;
        }
    };
    let loopback_period_ms = loopback_handle.metrics().negotiated_period_ms;
    let mut loopback_rx = match loopback_handle.take_capture_rx() {
        Some(rx) => rx,
        None => {
            println!("bench-loopback loopback stream exposes no consumer");
            return 1;
        }
    };

    let mut render_handle = match stream::open(render.clone()) {
        Ok(handle) => handle,
        Err(error) => {
            println!("bench-loopback render open failed: {error}");
            return 1;
        }
    };
    let render_period_ms = render_handle.metrics().negotiated_period_ms;
    let mut render_tx = match render_handle.take_render_tx() {
        Some(tx) => tx,
        None => {
            println!("bench-loopback render stream exposes no producer");
            return 1;
        }
    };
    // Re-prime after both endpoints are open: the loopback setup can take long
    // enough for the render worker to drain the initial silence frame.
    for _ in 0..vc_protocol::audio::DSP_FRAME_SAMPLES {
        let _ = render_tx.push(0.0);
    }

    let counters = Arc::new(RtCounters::new());
    let stop = Arc::new(AtomicBool::new(false));
    let fault = Arc::new(AtomicBool::new(false));
    let sent_chunks = Arc::new(AtomicU32::new(0));
    let ai_chunks = Arc::new(AtomicU32::new(0));

    let (inject_tx, mut inject_rx) = RingBuffer::<f32>::new(RB_CAP_TO_DSP_SAMPLES);
    let (post_tx, mut post_rx) = RingBuffer::<f32>::new(RB_INFER_TO_OUT_SAMPLES);
    let ai_enabled = ai_model.is_some();
    let (ai_producer, ai_consumer) = if ai_enabled {
        let (producer, consumer) = RingBuffer::<f32>::new(RB_DSP_TO_INFER_SAMPLES);
        (Some(producer), Some(consumer))
    } else {
        (None, None)
    };
    let (mut pre_post_tx, ai_post_tx, _dummy_guard) = if ai_enabled {
        let (dummy_tx, dummy_rx) = RingBuffer::<f32>::new(1);
        (dummy_tx, Some(post_tx), Some(dummy_rx))
    } else {
        (post_tx, None, None)
    };

    let pre_stop = stop.clone();
    let pre_fault = fault.clone();
    let pre_counters = counters.clone();
    let pre_sent = sent_chunks.clone();
    let pre_thread = thread::Builder::new()
        .name("bench-pre-dsp".to_string())
        .spawn(move || {
            let mut ai_tx = ai_producer;
            run_pre_dsp(PreDspContext {
                capture: &mut inject_rx,
                ai_tx: &mut ai_tx,
                post_tx: &mut pre_post_tx,
                dsp: &mut dsp,
                cfg: &cfg,
                stop: &pre_stop,
                fault: &pre_fault,
                counters: &pre_counters,
                sent_chunks: &pre_sent,
            });
        });

    let ai_thread =
        if let (Some(model), Some(mut rx), Some(mut tx)) = (ai_model, ai_consumer, ai_post_tx) {
            let ai_stop = stop.clone();
            let ai_fault = fault.clone();
            let ai_counters = counters.clone();
            let ai_count = ai_chunks.clone();
            Some(
                thread::Builder::new()
                    .name("bench-ai".to_string())
                    .spawn(move || {
                        let options = ConverterOptions {
                            max_threads: 2,
                            pin_efficiency_cores: true,
                        };
                        let mut converter =
                            match OnnxStreamingConverter::new(Path::new(&model), &options) {
                                Ok(converter) => converter,
                                Err(error) => {
                                    println!("bench-loopback AI construction failed: {error}");
                                    ai_fault.store(true, Ordering::Relaxed);
                                    return;
                                }
                            };
                        let mut resampler = match RateConverter::new() {
                            Ok(resampler) => resampler,
                            Err(error) => {
                                println!("bench-loopback AI resampler failed: {error}");
                                ai_fault.store(true, Ordering::Relaxed);
                                return;
                            }
                        };
                        let mut sola = Sola16k::new();
                        run_ai(AiContext {
                            ai_rx: &mut rx,
                            post_tx: &mut tx,
                            converter: &mut converter,
                            resampler: &mut resampler,
                            sola: &mut sola,
                            stop: &ai_stop,
                            fault: &ai_fault,
                            counters: &ai_counters,
                            infer_chunks: &ai_count,
                        });
                    }),
            )
        } else {
            None
        };

    let post_stop = stop.clone();
    let post_counters = counters.clone();
    let post_thread = thread::Builder::new()
        .name("bench-post-dsp".to_string())
        .spawn(move || {
            run_post(&mut post_rx, &mut render_tx, &post_stop, &post_counters);
        });

    let injections: Arc<Mutex<Vec<Instant>>> = Arc::new(Mutex::new(Vec::new()));
    let inject_log = injections.clone();
    let inject_counters = counters.clone();
    let start_gate = Arc::new(AtomicBool::new(false));
    let inject_gate = start_gate.clone();
    let injection_thread = thread::Builder::new()
        .name("bench-pulse".to_string())
        .spawn(move || {
            let mut tx = inject_tx;
            let blocks = pulses * PULSE_INTERVAL_BLOCKS + PULSE_INTERVAL_BLOCKS;
            let mut next = Instant::now();
            let mut pulse_block = 0usize;
            let mut started = false;
            loop {
                let block_start = next;
                let active = inject_gate.load(Ordering::Relaxed);
                if active {
                    started = true;
                }
                let mut samples = [0.0f32; 480];
                let block_index = pulse_block;
                if active {
                    pulse_block += 1;
                }
                if started && active && block_index.is_multiple_of(PULSE_INTERVAL_BLOCKS) {
                    let pulse_index = block_index / PULSE_INTERVAL_BLOCKS;
                    if pulse_index < pulses {
                        for (i, sample) in samples.iter_mut().take(PULSE_SAMPLES).enumerate() {
                            let t = i as f32 / 48_000.0;
                            *sample =
                                (t * 1_000.0 * 2.0 * core::f32::consts::PI).sin() * PULSE_AMPLITUDE;
                        }
                        if let Ok(mut log) = inject_log.lock() {
                            log.push(block_start);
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
                    inject_counters.add_overruns(dropped);
                }
                if started && pulse_block >= blocks {
                    break;
                }
                next += Duration::from_millis(10);
                let now = Instant::now();
                if next > now {
                    thread::sleep(next - now);
                }
            }
        });

    let detections: Arc<Mutex<Vec<Instant>>> = Arc::new(Mutex::new(Vec::new()));
    let max_amplitude: Arc<Mutex<f32>> = Arc::new(Mutex::new(0.0));
    let detect_log = detections.clone();
    let detect_max = max_amplitude.clone();
    let detect_stop = stop.clone();
    let detector_thread = thread::Builder::new()
        .name("bench-loopback-detect".to_string())
        .spawn(move || {
            let mut last_trigger = Instant::now()
                .checked_sub(DEAD_ZONE)
                .unwrap_or_else(Instant::now);
            while !detect_stop.load(Ordering::Relaxed) {
                match loopback_rx.pop() {
                    Ok(sample) => {
                        let now = Instant::now();
                        let amplitude = sample.abs();
                        if let Ok(mut max) = detect_max.lock() {
                            if amplitude > *max {
                                *max = amplitude;
                            }
                        }
                        if amplitude > DETECT_THRESHOLD
                            && now.duration_since(last_trigger) >= DEAD_ZONE
                        {
                            last_trigger = now;
                            if let Ok(mut log) = detect_log.lock() {
                                log.push(now);
                            }
                        }
                    }
                    Err(_) => thread::sleep(Duration::from_micros(200)),
                }
            }
        });

    thread::sleep(Duration::from_millis(500));
    counters.reset();
    render_handle.reset_counters();
    loopback_handle.reset_counters();
    start_gate.store(true, Ordering::Relaxed);

    let injection_result = match injection_thread {
        Ok(handle) => handle.join().is_ok(),
        Err(_) => false,
    };
    if !injection_result {
        println!("bench-loopback pulse thread failed");
        stop.store(true, Ordering::Relaxed);
        if let Ok(handle) = pre_thread {
            let _ = handle.join();
        }
        if let Ok(handle) = post_thread {
            let _ = handle.join();
        }
        if let Ok(handle) = detector_thread {
            let _ = handle.join();
        }
        if let Some(Ok(handle)) = ai_thread {
            let _ = handle.join();
        }
        let _ = render_handle.stop();
        let _ = loopback_handle.stop();
        return 1;
    }

    thread::sleep(Duration::from_millis(500));
    stop.store(true, Ordering::Relaxed);
    let ai_join = match ai_thread {
        Some(Ok(handle)) => handle.join().is_ok(),
        Some(Err(_)) => false,
        None => true,
    };
    let pre_join = match pre_thread {
        Ok(handle) => handle.join().is_ok(),
        Err(_) => false,
    };
    let post_join = match post_thread {
        Ok(handle) => handle.join().is_ok(),
        Err(_) => false,
    };
    let detector_join = match detector_thread {
        Ok(handle) => handle.join().is_ok(),
        Err(_) => false,
    };
    let render_metrics = render_handle.stop();
    let loop_metrics = loopback_handle.stop();

    let injection_times = injections.lock().map(|log| log.clone()).unwrap_or_default();
    let detection_times = detections.lock().map(|log| log.clone()).unwrap_or_default();
    let max_amplitude = max_amplitude.lock().map(|value| *value).unwrap_or(0.0);
    let mut latencies_ms: Vec<f64> = Vec::new();
    let mut detected_index = 0usize;
    for inject_time in &injection_times {
        while detected_index < detection_times.len()
            && detection_times[detected_index] < *inject_time
        {
            detected_index += 1;
        }
        if let Some(detect_time) = detection_times.get(detected_index) {
            if detect_time.duration_since(*inject_time) <= Duration::from_millis(200) {
                latencies_ms.push(detect_time.duration_since(*inject_time).as_secs_f64() * 1000.0);
                detected_index += 1;
            }
        }
    }
    latencies_ms.sort_by(f64::total_cmp);
    let median = percentile(&latencies_ms, 50.0);
    let p95 = percentile(&latencies_ms, 95.0);
    let net_median = median - loopback_period_ms as f64 / 2.0;

    println!(
        "bench-loopback mode={} render={} render_period_ms={render_period_ms:.3} loopback_period_ms={loopback_period_ms:.3} pulses={pulses} detected={} latency_samples={} max_amplitude={max_amplitude:.5} pre_frames={} ai_chunks={} median_ms={median:.3} p95_ms={p95:.3} net_median_ms={net_median:.3} render_overruns={} render_underruns={} loop_overruns={} loop_underruns={} pipeline_overruns={} fault={}",
        if ai_enabled { "ai" } else { "bypass" },
        render.name,
        detection_times.len(),
        latencies_ms.len(),
        sent_chunks.load(Ordering::Relaxed),
        ai_chunks.load(Ordering::Relaxed),
        render_metrics.overruns,
        render_metrics.underruns,
        loop_metrics.overruns,
        loop_metrics.underruns,
        counters.overruns(),
        fault.load(Ordering::Relaxed),
    );
    if latencies_ms.is_empty() {
        println!("bench-loopback FAIL: no pulse detected through loopback");
        return 1;
    }
    if !pre_join || !post_join || !detector_join || !ai_join {
        println!("bench-loopback FAIL: a pipeline thread panicked");
        return 1;
    }
    let latency_budget = if ai_enabled { 140.0 } else { 35.0 };
    let pass = detection_times.len() >= pulses.saturating_sub(1)
        && render_metrics.overruns == 0
        && render_metrics.underruns == 0
        && loop_metrics.overruns == 0
        && loop_metrics.underruns == 0
        && !fault.load(Ordering::Relaxed)
        && net_median <= latency_budget;
    println!(
        "bench-loopback verdict={} thresholds=detected>=pulses-1 xruns=0 net_median<={latency_budget}ms",
        if pass { "PASS" } else { "FAIL" }
    );
    if pass {
        0
    } else {
        1
    }
}

use crate::bench_stats::percentile;

#[cfg(test)]
#[path = "bench_loopback_tests.rs"]
mod tests;
