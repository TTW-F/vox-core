//! Real audio runtime: one WASAPI capture stream, one render stream, an
//! optional earback render stream, and a zero-allocation DSP loop between them.
//!
//! The UI's telemetry is measured from the frames that actually crossed this
//! loop. There is no synthetic fallback here: if a stream cannot be opened the
//! caller gets an error and the daemon reports `Faulted`.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use rtrb::{Consumer, Producer};
use vc_audio_io::stream::{open, StreamHandle, RENDER_CUSHION_MS, RENDER_PRIME_MS};
use vc_audio_io::AudioEndpointInfo;
use vc_dsp::{build_pipeline, DspPipeline, FrameAssembler, DSP_FRAME_SAMPLES};
use vc_protocol::audio::RB_INFER_TO_OUT_SAMPLES;
use vc_protocol::dsp::VadState;

use crate::dsp_cell::DspConfigCell;
use crate::wire::{WireCounters, WireVadState};

#[path = "runtime_ai.rs"]
mod ai;
pub use ai::AiConfig;

/// Optional Alpha neural runtime. Paths are local, gitignored assets; when the
/// variables are absent the engine stays in pure-DSP mode.
pub fn ai_config_from_env() -> Option<AiConfig> {
    let dir = std::path::PathBuf::from(std::env::var_os("VOX_MEANVC2_DIR")?);
    let speaker = std::path::PathBuf::from(std::env::var_os("VOX_MEANVC2_SPEAKER")?);
    Some(ai_config(dir, speaker))
}

/// Product path: look for an installed model under `%LOCALAPPDATA%`, then for
/// the development checkout's `bench/reports` beside the working directory.
/// No environment variable is required for a normal launch.
pub fn ai_config_from_standard_paths() -> Option<AiConfig> {
    if let Some(config) = ai_config_from_env() {
        return Some(config);
    }
    let mut candidates = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(
            std::path::PathBuf::from(local)
                .join("vox-core")
                .join("models")
                .join("meanvc2"),
        );
    }
    if let Ok(cwd) = std::env::current_dir() {
        for ancestor in cwd.ancestors().take(4) {
            candidates.push(ancestor.join("bench").join("reports").join("meanvc2_onnx"));
            candidates.push(ancestor.join("models").join("meanvc2"));
        }
    }
    for dir in candidates {
        let Some(model) = installed_model(&dir) else {
            continue;
        };
        let Some(speaker) = speaker_bin(&dir) else {
            continue;
        };
        return Some(ai_config(dir, speaker).with_model(model));
    }
    None
}

fn ai_config(dir: std::path::PathBuf, speaker: std::path::PathBuf) -> AiConfig {
    let model = std::env::var("VOX_MEANVC2_MODEL").unwrap_or_else(|_| "40ms".to_string());
    let threads = std::env::var("VOX_MEANVC2_THREADS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(2);
    AiConfig {
        dir,
        speaker,
        chunk_ms: if model == "120ms" { 120 } else { 40 },
        model,
        max_threads: threads.clamp(1, 2),
        pin_efficiency_cores: false,
    }
}

impl AiConfig {
    pub(crate) fn with_model(mut self, model: &str) -> Self {
        self.model = model.to_string();
        self.chunk_ms = if model == "120ms" { 120 } else { 40 };
        self
    }

    pub(crate) fn supports_model(&self, model: &str) -> bool {
        self.dir.join(format!("dit_{model}_first.onnx")).is_file()
            && self.dir.join(format!("vocos_head_{model}.onnx")).is_file()
    }
}

fn installed_model(dir: &std::path::Path) -> Option<&'static str> {
    if dir.join("dit_120ms_first.onnx").is_file() && dir.join("vocos_head_120ms.onnx").is_file() {
        Some("120ms")
    } else if dir.join("dit_40ms_first.onnx").is_file()
        && dir.join("vocos_head_40ms.onnx").is_file()
    {
        Some("40ms")
    } else {
        None
    }
}

fn speaker_bin(dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let direct = dir.join("speaker.f32bin");
    if direct.is_file() {
        return Some(direct);
    }
    let sibling = dir.parent()?.join("meanvc2_demo").join("speaker_bins");
    let mut entries = std::fs::read_dir(sibling).ok()?;
    entries.find_map(|entry| {
        let path = entry.ok()?.path();
        (path.extension()? == "f32bin").then_some(path)
    })
}

const VAD_SILENCE: u8 = 0;
const VAD_SPEECH: u8 = 1;
const VAD_HANGOVER: u8 = 2;

/// Values the control plane reads without touching the audio thread.
#[derive(Default)]
pub struct Telemetry {
    input_rms_bits: AtomicU32,
    output_rms_bits: AtomicU32,
    vad_state: AtomicU8,
    ai_sleeping: AtomicBool,
    frames: AtomicU64,
    push_overruns: AtomicU64,
}

impl Telemetry {
    pub fn input_rms(&self) -> f32 {
        f32::from_bits(self.input_rms_bits.load(Ordering::Relaxed))
    }

    pub fn output_rms(&self) -> f32 {
        f32::from_bits(self.output_rms_bits.load(Ordering::Relaxed))
    }

    pub fn vad_state(&self) -> WireVadState {
        match self.vad_state.load(Ordering::Relaxed) {
            VAD_SPEECH => WireVadState::Speech,
            VAD_HANGOVER => WireVadState::Hangover,
            _ => WireVadState::Silence,
        }
    }

    pub fn ai_sleeping(&self) -> bool {
        self.ai_sleeping.load(Ordering::Relaxed)
    }

    pub fn frames(&self) -> u64 {
        self.frames.load(Ordering::Relaxed)
    }

    pub fn push_overruns(&self) -> u64 {
        self.push_overruns.load(Ordering::Relaxed)
    }
}

fn frames_snapshot(telemetry: &Telemetry) -> WireCounters {
    WireCounters {
        underruns: 0,
        overruns: telemetry.push_overruns(),
        frames_processed: telemetry.frames(),
        chunks_processed: 0,
    }
}

fn rms(samples: &[f32]) -> f32 {
    let mut sum = 0.0f32;
    for &sample in samples {
        sum += sample * sample;
    }
    (sum / samples.len() as f32).sqrt()
}

/// Tops up a render ring to the requested silence cushion. The ring may already
/// hold samples primed at stream open; only the missing part is pushed.
fn prime_render(tx: &mut Producer<f32>, rate: u32, target_ms: u32, capacity: usize) {
    let target = ((rate as u64 * target_ms as u64 / 1000) as usize).min(capacity);
    let filled = capacity.saturating_sub(tx.slots());
    for _ in filled..target {
        if tx.push(0.0).is_err() {
            break;
        }
    }
}

fn store_vad(telemetry: &Telemetry, state: VadState) {
    telemetry.vad_state.store(
        match state {
            VadState::Silence => VAD_SILENCE,
            VadState::Speech => VAD_SPEECH,
            VadState::Hangover => VAD_HANGOVER,
        },
        Ordering::Relaxed,
    );
}

/// A running capture -> DSP -> render session.
pub struct Runtime {
    pub latency_ms: f32,
    pub telemetry: Arc<Telemetry>,
    capture: StreamHandle,
    render: StreamHandle,
    monitor: Option<StreamHandle>,
    stop: Arc<AtomicBool>,
    workers: Vec<JoinHandle<()>>,
    ai_counters: Option<Arc<vc_audio_io::RtCounters>>,
}

impl Runtime {
    /// Opens the requested endpoints and starts the processing thread.
    pub fn start(
        input: AudioEndpointInfo,
        output: AudioEndpointInfo,
        monitor: Option<AudioEndpointInfo>,
        dsp: Arc<DspConfigCell>,
        bypass: Arc<AtomicBool>,
        ai_config: Option<AiConfig>,
    ) -> Result<Self, String> {
        let cfg = dsp.load();
        let pipeline = build_pipeline(&cfg).map_err(|error| format!("构建 DSP 链失败：{error}"))?;
        let want_ai = ai_config.is_some();
        let ai_converter = if want_ai {
            let config = ai_config
                .as_ref()
                .ok_or_else(|| "AI 配置缺失".to_string())?;
            Some(ai::build_converter(config)?)
        } else {
            None
        };
        let ai_prime_ms = if want_ai { 200 } else { RENDER_PRIME_MS };

        let capture = open(input.clone()).map_err(|error| format!("打开输入设备失败：{error}"))?;
        let render = open(output.clone()).map_err(|error| format!("打开输出设备失败：{error}"))?;
        let monitor_stream = match monitor.clone() {
            Some(endpoint) => {
                Some(open(endpoint).map_err(|error| format!("打开耳返设备失败：{error}"))?)
            }
            None => None,
        };

        // Prime the earback ring with a real cushion so WASAPI does not count
        // the first events as underruns before the DSP thread starts.
        let mut monitor = monitor_stream;
        let monitor_tx = match monitor.as_mut() {
            Some(stream) => {
                let rate = stream.metrics().sample_rate;
                let mut tx = stream
                    .take_render_tx()
                    .ok_or_else(|| "耳返流没有输出队列".to_string())?;
                prime_render(
                    &mut tx,
                    rate,
                    ai_prime_ms,
                    vc_protocol::audio::RB_MONITOR_SAMPLES,
                );
                Some(tx)
            }
            None => None,
        };

        let mut capture = capture;
        let mut render = render;
        let capture_rx = capture
            .take_capture_rx()
            .ok_or_else(|| "输入流没有采集队列".to_string())?;
        let mut render_tx = render
            .take_render_tx()
            .ok_or_else(|| "输出流没有渲染队列".to_string())?;
        prime_render(
            &mut render_tx,
            render.metrics().sample_rate,
            ai_prime_ms,
            RB_INFER_TO_OUT_SAMPLES,
        );

        let capture_period = capture.metrics().negotiated_period_ms;
        let render_period = render.metrics().negotiated_period_ms;
        let ai_latency = ai_config
            .as_ref()
            .map_or(0.0, |config| config.chunk_ms as f32);
        // WASAPI period on both directions plus one 10 ms DSP frame and the
        // render cushion. AI mode adds the configured neural chunk.
        let latency_ms =
            capture_period + render_period + 10.0 + RENDER_CUSHION_MS as f32 + ai_latency;

        let stop = Arc::new(AtomicBool::new(false));
        let telemetry = Arc::new(Telemetry::default());
        let worker_telemetry = Arc::clone(&telemetry);
        let worker_stop = Arc::clone(&stop);
        let mut workers = Vec::new();
        let mut ai_counters = None;
        if let (Some(_config), Some(converter)) = (ai_config, ai_converter) {
            let session = ai::start(
                capture_rx,
                render_tx,
                monitor_tx,
                pipeline,
                Arc::clone(&dsp),
                Arc::clone(&telemetry),
                Arc::clone(&stop),
                converter,
                Arc::clone(&bypass),
            )?;
            workers = session.workers;
            ai_counters = Some(session.counters);
        } else {
            let worker = thread::Builder::new()
                .name("vox-engine-dsp".to_string())
                .spawn(move || {
                    process_loop(
                        capture_rx,
                        render_tx,
                        monitor_tx,
                        pipeline,
                        dsp,
                        bypass,
                        worker_stop,
                        worker_telemetry,
                    );
                })
                .map_err(|error| format!("启动 DSP 线程失败：{error}"))?;
            workers.push(worker);
        }

        Ok(Self {
            latency_ms,
            telemetry,
            capture,
            render,
            monitor,
            stop,
            workers,
            ai_counters,
        })
    }

    pub fn counters(&self) -> WireCounters {
        let capture = self.capture.metrics();
        let render = self.render.metrics();
        let monitor = self.monitor.as_ref().map(StreamHandle::metrics);
        let mut counters = frames_snapshot(&self.telemetry);
        counters.underruns =
            capture.underruns + render.underruns + monitor.map_or(0, |m| m.underruns);
        counters.overruns = counters.overruns
            + capture.overruns
            + render.overruns
            + monitor.map_or(0, |m| m.overruns)
            + self
                .ai_counters
                .as_ref()
                .map_or(0, |counters| counters.overruns());
        counters.underruns += self
            .ai_counters
            .as_ref()
            .map_or(0, |counters| counters.underruns());
        counters
    }

    /// Signals the DSP loop and both WASAPI streams to stop.
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
        let _ = self.capture.stop();
        let _ = self.render.stop();
        if let Some(monitor) = self.monitor.take() {
            let _ = monitor.stop();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn process_loop(
    mut capture_rx: Consumer<f32>,
    mut render_tx: Producer<f32>,
    mut monitor_tx: Option<Producer<f32>>,
    mut pipeline: DspPipeline,
    dsp_cell: Arc<DspConfigCell>,
    bypass: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    telemetry: Arc<Telemetry>,
) {
    let mut assembler = FrameAssembler::new();
    let mut frame = [0.0f32; DSP_FRAME_SAMPLES];
    let mut out = [0.0f32; DSP_FRAME_SAMPLES];

    while !stop.load(Ordering::Relaxed) {
        let mut progressed = false;
        while let Ok(sample) = capture_rx.pop() {
            progressed = true;
            if assembler.append(&[sample]) == 0 {
                break;
            }
            while assembler.take_frame(&mut frame) {
                let raw_rms = rms(&frame);
                let pass_through = bypass.load(Ordering::Relaxed);
                let output_rms;
                if pass_through {
                    out.copy_from_slice(&frame);
                    output_rms = raw_rms;
                    telemetry.vad_state.store(VAD_SILENCE, Ordering::Relaxed);
                    telemetry.ai_sleeping.store(true, Ordering::Relaxed);
                } else {
                    let frame_telemetry =
                        pipeline.process_frame(&frame, &mut out, &dsp_cell.load());
                    output_rms = frame_telemetry.rms_level;
                    store_vad(&telemetry, frame_telemetry.vad_state);
                    telemetry
                        .ai_sleeping
                        .store(frame_telemetry.ai_sleeping, Ordering::Relaxed);
                }

                let mut dropped = 0u64;
                for &sample in out.iter() {
                    if render_tx.push(sample).is_err() {
                        dropped += 1;
                    }
                }
                if let Some(tx) = monitor_tx.as_mut() {
                    for &sample in out.iter() {
                        let _ = tx.push(sample);
                    }
                }
                if dropped > 0 {
                    telemetry
                        .push_overruns
                        .fetch_add(dropped, Ordering::Relaxed);
                }

                telemetry
                    .input_rms_bits
                    .store(raw_rms.to_bits(), Ordering::Relaxed);
                telemetry
                    .output_rms_bits
                    .store(output_rms.to_bits(), Ordering::Relaxed);
                telemetry.frames.fetch_add(1, Ordering::Relaxed);
            }
        }
        if !progressed {
            thread::yield_now();
        }
    }
}
