//! `bench-tap`: three-point real-time audio probe.
//!
//! Records the same 1 kHz-free real microphone take at three nodes:
//!   tap1: capture ring (after WASAPI mix-down and 48 kHz conversion)
//!   tap2: render feed (after the DSP chain / bypass copy)
//!   tap3: WASAPI loopback of the render endpoint (what the virtual mic hears)
//!
//! Each tap is written as 16-bit mono WAV plus a numeric health report so a
//! periodic zero-fill, clipping or channel-interleave fault can be located
//! without guessing.
//!
//! Usage (run from the repo root, with the engine stopped or sharing the
//! devices in shared mode):
//!   cargo run -p vc-engine --bin bench-tap -- --seconds 5
//!   cargo run -p vc-engine --bin bench-tap -- --seconds 5 --dsp --denoise

use std::fmt::Write as _;
use std::fs;
use std::thread;
use std::time::{Duration, Instant};

use vc_audio_io::device;
use vc_audio_io::stream::{self, StreamHandle};
use vc_audio_io::{AudioEndpointInfo, EndpointFlow};
use vc_dsp::{build_pipeline, DspConfig, DspPipeline, FrameAssembler, DSP_FRAME_SAMPLES};

const WARMUP: Duration = Duration::from_millis(1000);
const TICK_SLEEP: Duration = Duration::from_millis(1);
const TAP_RATE: u32 = 48_000;

mod args;
mod report;
use args::{parse_args, prime_render, select_endpoint};
use report::{align, analyze, difference, residual_db, write_wav};

fn main() {
    std::process::exit(run());
}

fn run() -> i32 {
    let args = parse_args();

    let endpoints = match device::enumerate_active() {
        Ok(list) => list,
        Err(error) => {
            println!("bench-tap enumerate failed: {error}");
            return 1;
        }
    };
    let input = match select_endpoint(&endpoints, EndpointFlow::Capture, args.input.as_deref()) {
        Some(endpoint) => endpoint,
        None => {
            println!("bench-tap no capture endpoint matched");
            return 1;
        }
    };
    let output = match select_endpoint(&endpoints, EndpointFlow::Render, args.output.as_deref()) {
        Some(endpoint) => endpoint,
        None => {
            println!("bench-tap no render endpoint matched");
            return 1;
        }
    };

    if let Err(error) = fs::create_dir_all(&args.out_dir) {
        println!(
            "bench-tap cannot create {}: {error}",
            args.out_dir.display()
        );
        return 1;
    }

    // Build the DSP chain before opening any stream: loading the denoiser can
    // take hundreds of milliseconds, and doing it after the render stream has
    // started would drain the initial cushion and register startup xruns.
    let cfg = DspConfig {
        denoise_enabled: args.denoise,
        walkie_talkie_enabled: args.walkie,
        vad_enabled: false,
        ..Default::default()
    };
    let mut pipeline: Option<DspPipeline> = if args.process {
        match build_pipeline(&cfg) {
            Ok(pipeline) => Some(pipeline),
            Err(error) => {
                println!("bench-tap DSP build failed: {error}");
                return 1;
            }
        }
    } else {
        None
    };

    let mut capture = match stream::open(input.clone()) {
        Ok(handle) => handle,
        Err(error) => {
            println!("bench-tap capture open failed: {error}");
            return 1;
        }
    };
    let mut capture_rx = match capture.take_capture_rx() {
        Some(rx) => rx,
        None => {
            println!("bench-tap capture endpoint exposes no consumer");
            return 1;
        }
    };

    let mut render = match stream::open(output.clone()) {
        Ok(handle) => handle,
        Err(error) => {
            println!("bench-tap render open failed: {error}");
            return 1;
        }
    };
    let render_rate = render.metrics().sample_rate;
    let mut render_tx = match render.take_render_tx() {
        Some(tx) => tx,
        None => {
            println!("bench-tap render endpoint exposes no producer");
            return 1;
        }
    };
    prime_render(
        &mut render_tx,
        render_rate,
        vc_audio_io::stream::RENDER_PRIME_MS,
        vc_protocol::audio::RB_INFER_TO_OUT_SAMPLES,
    );

    let mut loopback_handle = if args.loopback {
        let info = AudioEndpointInfo {
            flow: EndpointFlow::Loopback,
            ..output.clone()
        };
        match stream::open(info) {
            Ok(handle) => Some(handle),
            Err(error) => {
                println!("bench-tap loopback open failed (tap3 skipped): {error}");
                None
            }
        }
    } else {
        None
    };
    let mut loopback_rx = loopback_handle
        .as_mut()
        .and_then(StreamHandle::take_capture_rx);

    let capacity = args.seconds.saturating_mul(TAP_RATE as usize) + 4_800;
    let mut tap1: Vec<f32> = Vec::with_capacity(capacity);
    let mut tap2: Vec<f32> = Vec::with_capacity(capacity);
    let mut tap3: Vec<f32> = Vec::with_capacity(capacity);
    let mut assembler = FrameAssembler::new();
    let mut frame = [0.0f32; DSP_FRAME_SAMPLES];
    let mut out = [0.0f32; DSP_FRAME_SAMPLES];
    let mut capture_overruns = 0usize;
    let mut render_overruns = 0usize;

    let started = Instant::now();
    let record_at = started + WARMUP;
    let end_at = record_at + Duration::from_secs(args.seconds as u64);
    let mut counters_reset = false;

    while Instant::now() < end_at {
        let recording = Instant::now() >= record_at;
        if recording && !counters_reset {
            // Report only the active take: stream open and DSP model loading
            // are not part of the audio-quality verdict.
            capture.reset_counters();
            render.reset_counters();
            if let Some(handle) = loopback_handle.as_ref() {
                handle.reset_counters();
            }
            counters_reset = true;
        }
        let mut progressed = false;

        while let Ok(sample) = capture_rx.pop() {
            progressed = true;
            if recording {
                tap1.push(sample);
            }
            if assembler.append(&[sample]) == 0 {
                capture_overruns += 1;
                break;
            }
            while assembler.take_frame(&mut frame) {
                if let Some(dsp) = pipeline.as_mut() {
                    let _ = dsp.process_frame(&frame, &mut out, &cfg);
                } else {
                    out.copy_from_slice(&frame);
                }
                for &value in out.iter() {
                    if recording {
                        tap2.push(value);
                    }
                    if render_tx.push(value).is_err() {
                        render_overruns += 1;
                    }
                }
            }
        }

        if let Some(rx) = loopback_rx.as_mut() {
            while let Ok(sample) = rx.pop() {
                progressed = true;
                if recording {
                    tap3.push(sample);
                }
            }
        }

        if !progressed {
            thread::sleep(TICK_SLEEP);
        }
    }

    let capture_metrics = capture.stop();
    let render_metrics = render.stop();
    let loop_metrics = loopback_handle.map(StreamHandle::stop);

    let mut report = String::new();
    let _ = writeln!(
        report,
        "bench-tap seconds={} mode={} denoise={} walkie={}",
        args.seconds,
        if pipeline.is_some() { "dsp" } else { "bypass" },
        args.denoise,
        args.walkie
    );
    let _ = writeln!(
        report,
        "input={} output={} render_period_ms={:.3} render_rate={}",
        input.name, output.name, render_metrics.negotiated_period_ms, render_rate
    );
    let _ = writeln!(
        report,
        "capture_overruns={capture_overruns} render_overruns={render_overruns} \
        stream_capture_overruns={} stream_capture_underruns={} stream_render_overruns={} \
        stream_render_underruns={}",
        capture_metrics.overruns,
        capture_metrics.underruns,
        render_metrics.overruns,
        render_metrics.underruns
    );

    let stats1 = analyze(&tap1);
    let stats2 = analyze(&tap2);
    let stats3 = analyze(&tap3);
    let _ = writeln!(report, "tap1 {stats1}");
    let _ = writeln!(report, "tap2 {stats2}");
    let _ = writeln!(report, "tap3 {stats3}");

    if !tap1.is_empty() && !tap2.is_empty() {
        let aligned = tap2.len().min(tap1.len());
        let diff = difference(&tap1[..aligned], &tap2[..aligned]);
        let _ = writeln!(
            report,
            "tap1_to_tap2 max_abs={:.9} rms={:.9}",
            diff.0, diff.1
        );
    }
    if !tap2.is_empty() && !tap3.is_empty() {
        match align(&tap2, &tap3, 9_600, 8_000) {
            Some((lag, corr)) => {
                let residual = residual_db(&tap2, &tap3, lag, 8_000);
                let _ = writeln!(
                    report,
                    "tap2_to_tap3 lag_samples={lag} corr={corr:.5} residual_db={residual:.2}"
                );
            }
            None => {
                let _ = writeln!(report, "tap2_to_tap3 alignment unavailable");
            }
        }
    }

    let _ = writeln!(
        report,
        "loopback_overruns={} loopback_underruns={}",
        loop_metrics.map_or(0, |metrics| metrics.overruns),
        loop_metrics.map_or(0, |metrics| metrics.underruns)
    );

    let files = [
        ("tap1_after_capture.wav", &tap1),
        ("tap2_after_dsp.wav", &tap2),
        ("tap3_loopback.wav", &tap3),
    ];
    let mut written = 0usize;
    for (name, samples) in files {
        if samples.is_empty() {
            continue;
        }
        let path = args.out_dir.join(name);
        match write_wav(&path, TAP_RATE, samples) {
            Ok(()) => {
                written += 1;
                let _ = writeln!(report, "wrote {} frames={}", path.display(), samples.len());
            }
            Err(error) => {
                let _ = writeln!(report, "FAILED to write {}: {error}", path.display());
            }
        }
    }

    let report_path = args.out_dir.join("health.txt");
    if let Err(error) = fs::write(&report_path, &report) {
        println!("bench-tap report write failed: {error}");
    }
    print!("{report}");
    if written == 0 {
        println!("bench-tap FAIL: no tap file written");
        return 1;
    }
    0
}
