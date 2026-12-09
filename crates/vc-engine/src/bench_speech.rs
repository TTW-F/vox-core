//! Continuous-speech HIL probe: 16 kHz source -> real DSP/AI/render -> WASAPI
//! loopback WAV. This is the 5-minute Alpha acceptance harness; it intentionally
//! runs the same `run_pre_dsp` / `run_ai` / `run_post` threads as the daemon.

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use rtrb::RingBuffer;
use vc_audio_io::stream;
use vc_audio_io::{
    device, AudioEndpointInfo, EndpointFlow, RtCounters, RB_CAP_TO_DSP_SAMPLES,
    RB_INFER_TO_OUT_SAMPLES,
};
use vc_dsp::{build_pipeline, DspConfig, RateConverter, RB_DSP_TO_INFER_SAMPLES};

use crate::bench_ai::{spawn_ai, AiSpawnArgs};
use crate::pipeline::{run_post, run_pre_dsp, PreDspContext};

pub struct SpeechArgs<'a> {
    pub device_substr: Option<&'a str>,
    pub source_f32: &'a str,
    pub seconds: u64,
    pub out_wav: &'a str,
    pub denoise: bool,
    pub meanvc2_dir: Option<&'a str>,
    pub speaker_bin: Option<&'a str>,
    pub meanvc2_model: &'a str,
}

pub fn run(args: SpeechArgs<'_>) -> i32 {
    let source = match read_f32(args.source_f32) {
        Ok(samples) if !samples.is_empty() => samples,
        Ok(_) => {
            println!("bench-speech source is empty");
            return 1;
        }
        Err(error) => {
            println!("bench-speech source read failed: {error}");
            return 1;
        }
    };
    let endpoints = match device::enumerate_active() {
        Ok(list) => list,
        Err(error) => {
            println!("bench-speech enumeration failed: {error}");
            return 1;
        }
    };
    let renders: Vec<AudioEndpointInfo> = endpoints
        .into_iter()
        .filter(|endpoint| endpoint.flow == EndpointFlow::Render)
        .collect();
    let render = match select_render(&renders, args.device_substr) {
        Some(render) => render,
        None => {
            println!("bench-speech no matching render endpoint");
            return 1;
        }
    };
    let loopback = match device::loopback_view(std::slice::from_ref(&render))
        .into_iter()
        .next()
    {
        Some(info) => info,
        None => {
            println!("bench-speech could not build a loopback view");
            return 1;
        }
    };

    let cfg = DspConfig {
        denoise_enabled: args.denoise,
        // This probe measures the continuous AI path; VAD gating is exercised
        // separately by the daemon. Keeping VAD off prevents a low-energy word
        // from turning into an artificial digital-silence gap.
        vad_enabled: false,
        ..Default::default()
    };
    let mut dsp = match build_pipeline(&cfg) {
        Ok(pipeline) => pipeline,
        Err(error) => {
            println!("bench-speech DSP build failed: {error}");
            return 1;
        }
    };

    let mut loopback_handle = match stream::open(loopback) {
        Ok(handle) => handle,
        Err(error) => {
            println!("bench-speech loopback open failed: {error}");
            return 1;
        }
    };
    let mut loopback_rx = match loopback_handle.take_capture_rx() {
        Some(rx) => rx,
        None => {
            println!("bench-speech loopback has no consumer");
            return 1;
        }
    };
    let mut render_handle = match stream::open(render.clone()) {
        Ok(handle) => handle,
        Err(error) => {
            println!("bench-speech render open failed: {error}");
            return 1;
        }
    };
    let mut render_tx = match render_handle.take_render_tx() {
        Some(tx) => tx,
        None => {
            println!("bench-speech render has no producer");
            return 1;
        }
    };

    let rate = render_handle.metrics().sample_rate;
    let prime_target = ((rate as u64 * 200 / 1000) as usize).min(RB_INFER_TO_OUT_SAMPLES * 2);
    let current = render_tx.slots();
    for _ in current..prime_target {
        let _ = render_tx.push(0.0);
    }

    let counters = Arc::new(RtCounters::new());
    let stop = Arc::new(AtomicBool::new(false));
    let fault = Arc::new(AtomicBool::new(false));
    let recording = Arc::new(AtomicBool::new(false));
    let sent = Arc::new(AtomicU32::new(0));
    let ai_chunks = Arc::new(AtomicU32::new(0));
    let feed_drops = Arc::new(AtomicU64::new(0));

    let ai_enabled = args.meanvc2_dir.is_some();
    let (mut inject_tx, mut inject_rx) = RingBuffer::<f32>::new(RB_CAP_TO_DSP_SAMPLES);
    let (post_tx, mut post_rx) = RingBuffer::<f32>::new(RB_INFER_TO_OUT_SAMPLES * 2);
    let (ai_producer, ai_consumer) = if ai_enabled {
        let (producer, consumer) = RingBuffer::<f32>::new(RB_DSP_TO_INFER_SAMPLES * 2);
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
    let pre_sent = sent.clone();
    let pre_thread = thread::Builder::new()
        .name("bench-speech-pre".to_string())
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

    let ai_thread = if let (Some(rx), Some(tx)) = (ai_consumer, ai_post_tx) {
        Some(spawn_ai(
            AiSpawnArgs {
                model: None,
                meanvc2_dir: args.meanvc2_dir.map(str::to_string),
                speaker_bin: args.speaker_bin.map(str::to_string),
                meanvc2_model: args.meanvc2_model.to_string(),
            },
            rx,
            tx,
            stop.clone(),
            fault.clone(),
            counters.clone(),
            ai_chunks.clone(),
        ))
    } else {
        None
    };

    let post_stop = stop.clone();
    let post_counters = counters.clone();
    let post_thread = thread::Builder::new()
        .name("bench-speech-post".to_string())
        .spawn(move || run_post(&mut post_rx, &mut render_tx, &post_stop, &post_counters));

    let feed_stop = stop.clone();
    let feed_fault = fault.clone();
    let feed_drop_counter = feed_drops.clone();
    let feed_thread = thread::Builder::new()
        .name("bench-speech-feed".to_string())
        .spawn(move || {
            if feed_loop(
                &source,
                args.seconds,
                &mut inject_tx,
                &feed_stop,
                &feed_fault,
                &feed_drop_counter,
            )
            .is_err()
            {
                feed_fault.store(true, Ordering::Relaxed);
            }
        });

    let capture_stop = stop.clone();
    let capture_recording = recording.clone();
    let capture_thread = thread::Builder::new()
        .name("bench-speech-capture".to_string())
        .spawn(move || capture_loop(&mut loopback_rx, &capture_stop, &capture_recording));

    // Skip the deterministic 160 ms MeanVC analysis fill + KV warm-up. The
    // render ring is primed to 200 ms, so this is measurement hygiene, not a
    // workaround for a steady-state underrun.
    thread::sleep(Duration::from_millis(1500));
    counters.reset();
    render_handle.reset_counters();
    loopback_handle.reset_counters();
    recording.store(true, Ordering::Relaxed);

    thread::sleep(Duration::from_secs(args.seconds));
    recording.store(false, Ordering::Relaxed);
    thread::sleep(Duration::from_millis(300));
    stop.store(true, Ordering::Relaxed);

    let _ = feed_thread.map(|handle| handle.join());
    let _ = pre_thread.map(|handle| handle.join());
    let ai_join = match ai_thread {
        Some(Ok(handle)) => Some(handle.join().is_ok()),
        Some(Err(_)) => Some(false),
        None => None,
    };
    let _ = post_thread.map(|handle| handle.join());
    let captured = capture_thread.map(|handle| handle.join());

    let render_metrics = render_handle.stop();
    let loop_metrics = loopback_handle.stop();
    let samples = match captured {
        Ok(Ok(samples)) => samples,
        _ => Vec::new(),
    };
    let peak = samples.iter().fold(0.0f32, |acc, value| acc.max(value.abs()));
    let rms = if samples.is_empty() {
        0.0
    } else {
        (samples.iter().map(|v| v * v).sum::<f32>() / samples.len() as f32).sqrt()
    };
    let zero_runs = zero_runs(&samples);
    if let Err(error) = write_wav(Path::new(args.out_wav), &samples, rate) {
        println!("bench-speech WAV write failed: {error}");
        return 1;
    }

    let ai_ok = match ai_join {
        Some(ok) => ok,
        None => true,
    };
    println!(
        "bench-speech mode={} source={} seconds={} captured_s={:.3} samples={} peak={peak:.4} rms={rms:.4} zero_runs={zero_runs} sent_frames={} ai_chunks={} feed_drops={} render_overruns={} render_underruns={} loop_overruns={} loop_underruns={} pipeline_overruns={} fault={} wav={}",
        if ai_enabled { "ai" } else { "bypass" },
        args.source_f32,
        args.seconds,
        samples.len() as f32 / rate as f32,
        samples.len(),
        sent.load(Ordering::Relaxed),
        ai_chunks.load(Ordering::Relaxed),
        feed_drops.load(Ordering::Relaxed),
        render_metrics.overruns,
        render_metrics.underruns,
        loop_metrics.overruns,
        loop_metrics.underruns,
        counters.overruns(),
        fault.load(Ordering::Relaxed),
        args.out_wav,
    );
    if !ai_ok || samples.is_empty() || fault.load(Ordering::Relaxed) {
        return 1;
    }
    0
}

fn select_render(
    renders: &[AudioEndpointInfo],
    pattern: Option<&str>,
) -> Option<AudioEndpointInfo> {
    if let Some(pattern) = pattern {
        return device::find_by_name_substring(renders, pattern)
            .first()
            .map(|endpoint| (*endpoint).clone());
    }
    renders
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
        .or_else(|| renders.first())
        .cloned()
}

fn read_f32(path: &str) -> Result<Vec<f32>, String> {
    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    if bytes.len() % 4 != 0 {
        return Err("f32 file length is not a multiple of 4".to_string());
    }
    Ok(bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| f32::from_le_bytes(*bytes))
        .collect())
}

fn feed_loop(
    source: &[f32],
    seconds: u64,
    tx: &mut rtrb::Producer<f32>,
    stop: &AtomicBool,
    fault: &AtomicBool,
    drops: &AtomicU64,
) -> Result<(), String> {
    let mut up = RateConverter::new().map_err(|error| error.to_string())?;
    let mut low = [0.0f32; 160];
    let mut high = [0.0f32; vc_protocol::audio::DSP_FRAME_SAMPLES];
    let mut position = 0usize;
    let mut next = Instant::now();
    let end = next + Duration::from_secs(seconds + 3);
    while !stop.load(Ordering::Relaxed) && Instant::now() < end {
        for sample in low.iter_mut() {
            *sample = source[position];
            position += 1;
            if position == source.len() {
                position = 0;
            }
        }
        up.upsample_frame(&low, &mut high)
            .map_err(|error| error.to_string())?;
        for &sample in high.iter() {
            if tx.push(sample).is_err() {
                drops.fetch_add(1, Ordering::Relaxed);
            }
        }
        next += Duration::from_millis(10);
        let now = Instant::now();
        if next < now {
            next = now + Duration::from_millis(10);
        } else {
            thread::sleep(next - now);
        }
    }
    let _ = fault;
    Ok(())
}

fn capture_loop(
    rx: &mut rtrb::Consumer<f32>,
    stop: &AtomicBool,
    recording: &AtomicBool,
) -> Vec<f32> {
    let mut samples = Vec::with_capacity(48_000 * 8);
    while !stop.load(Ordering::Relaxed) {
        match rx.pop() {
            Ok(sample) => {
                if recording.load(Ordering::Relaxed) {
                    samples.push(sample);
                }
            }
            Err(_) => thread::sleep(Duration::from_micros(200)),
        }
    }
    while let Ok(sample) = rx.pop() {
        if recording.load(Ordering::Relaxed) {
            samples.push(sample);
        }
    }
    samples
}

fn zero_runs(samples: &[f32]) -> usize {
    let mut runs = 0usize;
    let mut inside = false;
    for sample in samples {
        if sample.abs() < 1e-7 {
            if !inside {
                inside = true;
                runs += 1;
            }
        } else {
            inside = false;
        }
    }
    runs
}

fn write_wav(path: &Path, samples: &[f32], rate: u32) -> Result<(), String> {
    let data_len = samples.len().saturating_mul(2) as u32;
    let mut bytes = Vec::with_capacity(44 + data_len as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36u32 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    for &sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * 32_767.0) as i16;
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    fs::write(path, bytes).map_err(|error| error.to_string())
}
