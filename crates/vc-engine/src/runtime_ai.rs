//! Four-thread neural runtime: capture/DSP -> 16 kHz ring -> MeanVC 2 ->
//! 48 kHz post ring -> render (+ earback). Kept separate from the zero-AI
//! `process_loop` so the bypass path stays allocation-free and cheap.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use rtrb::{Consumer, Producer, RingBuffer};
use vc_audio_io::RtCounters;
use vc_dsp::{DspPipeline, FrameAssembler, RateConverter, DSP_FRAME_SAMPLES};
use vc_inference::{MeanVc2OnnxConverter, MeanVc2Options, MeanVc2Paths, VoiceConverter};
use vc_protocol::audio::PREROLL_FRAMES_48K;
use vc_protocol::audio::{RB_DSP_TO_INFER_SAMPLES, RB_INFER_TO_OUT_SAMPLES};
use vc_protocol::dsp::VadState;

use super::{Telemetry, VAD_SILENCE};
use crate::pipeline::{run_ai, AiContext};

#[derive(Clone)]
pub struct AiConfig {
    pub dir: PathBuf,
    pub speaker: PathBuf,
    pub model: String,
    pub chunk_ms: u32,
    pub max_threads: usize,
    pub pin_efficiency_cores: bool,
}

pub(super) struct AiSession {
    pub workers: Vec<JoinHandle<()>>,
    pub counters: Arc<RtCounters>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn start(
    mut capture_rx: Consumer<f32>,
    render_tx: Producer<f32>,
    monitor_tx: Option<Producer<f32>>,
    mut pipeline: DspPipeline,
    dsp: Arc<super::DspConfigCell>,
    telemetry: Arc<Telemetry>,
    stop: Arc<AtomicBool>,
    converter: Box<dyn VoiceConverter>,
    bypass: Arc<AtomicBool>,
) -> Result<AiSession, String> {
    let counters = Arc::new(RtCounters::new());
    let fault = Arc::new(AtomicBool::new(false));
    let ai_chunks = Arc::new(AtomicU32::new(0));

    let (ai_tx, ai_rx) = RingBuffer::<f32>::new(RB_DSP_TO_INFER_SAMPLES * 2);
    let (post_tx, post_rx) = RingBuffer::<f32>::new(RB_INFER_TO_OUT_SAMPLES * 2);

    let pre_stop = stop.clone();
    let pre_counters = counters.clone();
    let pre_telemetry = telemetry.clone();
    let pre_fault = fault.clone();
    let pre_thread = thread::Builder::new()
        .name("vox-engine-pre".to_string())
        .spawn(move || {
            pre_loop(
                &mut capture_rx,
                ai_tx,
                &mut pipeline,
                &dsp,
                &pre_telemetry,
                &pre_stop,
                &pre_fault,
                &pre_counters,
            );
        })
        .map_err(|error| format!("启动 AI 前置线程失败：{error}"))?;

    let ai_stop = stop.clone();
    let ai_fault = fault.clone();
    let ai_counters = counters.clone();
    let post_bypass = Arc::clone(&bypass);
    let ai_bypass = bypass;
    let ai_thread = thread::Builder::new()
        .name("vox-engine-ai".to_string())
        .spawn(move || {
            let mut converter = converter;
            let mut resampler = match RateConverter::new() {
                Ok(resampler) => resampler,
                Err(_) => {
                    ai_fault.store(true, Ordering::Relaxed);
                    return;
                }
            };
            let mut ai_rx = ai_rx;
            let mut post_tx = post_tx;
            run_ai(AiContext {
                ai_rx: &mut ai_rx,
                post_tx: &mut post_tx,
                converter: converter.as_mut(),
                resampler: &mut resampler,
                stop: &ai_stop,
                fault: &ai_fault,
                counters: &ai_counters,
                infer_chunks: &ai_chunks,
                bypass: &ai_bypass,
            });
        })
        .map_err(|error| format!("启动 AI 推理线程失败：{error}"))?;

    let post_stop = stop.clone();
    let post_counters = counters.clone();
    let post_telemetry = telemetry;
    let post_thread = thread::Builder::new()
        .name("vox-engine-post".to_string())
        .spawn(move || {
            let mut monitor_tx = monitor_tx;
            post_loop(
                post_rx,
                render_tx,
                monitor_tx.as_mut(),
                &post_telemetry,
                &post_stop,
                &post_bypass,
                &post_counters,
            );
        })
        .map_err(|error| format!("启动 AI 后置线程失败：{error}"))?;

    let workers = vec![pre_thread, ai_thread, post_thread];
    Ok(AiSession { workers, counters })
}

pub(super) fn build_converter(config: &AiConfig) -> Result<Box<dyn VoiceConverter + Send>, String> {
    let model = if config.model == "120ms" {
        "120ms"
    } else {
        "40ms"
    };
    let stages = vec![
        Path::new(&config.dir).join(format!("dit_{model}_stream_s0.onnx")),
        Path::new(&config.dir).join(format!("dit_{model}_stream_s1.onnx")),
        Path::new(&config.dir).join(format!("dit_{model}_stream_s2.onnx")),
    ];
    let paths = MeanVc2Paths {
        asr: Path::new(&config.dir).join(format!("fastu2pp_{model}.onnx")),
        dit_first: Path::new(&config.dir).join(format!("dit_{model}_first.onnx")),
        dit_stages: stages,
        vocos: Path::new(&config.dir).join(format!("vocos_head_{model}.onnx")),
    };
    let options = MeanVc2Options {
        max_threads: config.max_threads,
        pin_efficiency_cores: config.pin_efficiency_cores,
        chunk_frames: if model == "120ms" { 12 } else { 4 },
    };
    let mut converter = MeanVc2OnnxConverter::new(&paths, &options)
        .map_err(|error| format!("加载 MeanVC2 模型失败：{error}"))?;
    let bytes =
        std::fs::read(&config.speaker).map_err(|error| format!("读取音色嵌入失败：{error}"))?;
    if bytes.len() % 4 != 0 {
        return Err("音色嵌入长度不是 4 的倍数".to_string());
    }
    let embedding: Vec<f32> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| f32::from_le_bytes(*bytes))
        .collect();
    converter
        .set_speaker_embedding(&embedding)
        .map_err(|error| format!("设置音色嵌入失败：{error}"))?;
    Ok(Box::new(converter))
}

#[allow(clippy::too_many_arguments)]
fn pre_loop(
    capture: &mut Consumer<f32>,
    mut ai_tx: Producer<f32>,
    pipeline: &mut DspPipeline,
    dsp: &super::DspConfigCell,
    telemetry: &Telemetry,
    stop: &AtomicBool,
    fault: &AtomicBool,
    counters: &RtCounters,
) {
    let mut assembler = FrameAssembler::new();
    let mut frame = [0.0f32; DSP_FRAME_SAMPLES];
    let mut out = [0.0f32; DSP_FRAME_SAMPLES];
    let mut low = [0.0f32; 160];
    let mut chunk = [0.0f32; 640];
    let mut chunk_fill = 0usize;
    let mut preroll = [0.0f32; PREROLL_FRAMES_48K * DSP_FRAME_SAMPLES];
    let mut was_sleeping = true;

    while !stop.load(Ordering::Relaxed) {
        let mut progressed = false;
        while let Ok(sample) = capture.pop() {
            progressed = true;
            if assembler.append(&[sample]) == 0 {
                break;
            }
            while assembler.take_frame(&mut frame) {
                let raw_rms = rms(&frame);
                let cfg = dsp.load();
                let frame_telemetry = pipeline.process_frame(&frame, &mut out, &cfg);
                telemetry
                    .input_rms_bits
                    .store(raw_rms.to_bits(), Ordering::Relaxed);
                telemetry
                    .vad_state
                    .store(vad_byte(frame_telemetry.vad_state), Ordering::Relaxed);
                telemetry
                    .ai_sleeping
                    .store(frame_telemetry.ai_sleeping, Ordering::Relaxed);
                telemetry.frames.fetch_add(1, Ordering::Relaxed);

                if frame_telemetry.ai_sleeping {
                    // Do not feed room noise or zero padding to the vocoder:
                    // it turns either into breathy "non-mic" artefacts. The
                    // render side is muted by the post-loop VAD gate instead.
                    // Skip the resampler too: replaying pre-roll later must
                    // continue from the last speech frame, not from "now".
                    chunk_fill = 0;
                    was_sleeping = true;
                    continue;
                }

                if !downsample(pipeline, &out, &mut low) {
                    fault.store(true, Ordering::Relaxed);
                    return;
                }

                if was_sleeping {
                    let len = pipeline.drain_preroll(&mut preroll);
                    for block in 0..(len / DSP_FRAME_SAMPLES) {
                        let src =
                            &preroll[block * DSP_FRAME_SAMPLES..(block + 1) * DSP_FRAME_SAMPLES];
                        let mut pre_frame = [0.0f32; DSP_FRAME_SAMPLES];
                        pre_frame.copy_from_slice(src);
                        let mut pre_low = [0.0f32; 160];
                        if !downsample(pipeline, &pre_frame, &mut pre_low) {
                            fault.store(true, Ordering::Relaxed);
                            return;
                        }
                        push_samples(&mut ai_tx, &pre_low, counters);
                    }
                    was_sleeping = false;
                }

                chunk[chunk_fill..chunk_fill + 160].copy_from_slice(&low);
                chunk_fill += 160;
                if chunk_fill == chunk.len() {
                    push_samples(&mut ai_tx, &chunk, counters);
                    chunk_fill = 0;
                }
            }
        }
        if !progressed {
            thread::yield_now();
        }
    }
}

fn post_loop(
    mut post_rx: Consumer<f32>,
    mut render_tx: Producer<f32>,
    monitor_tx: Option<&mut Producer<f32>>,
    telemetry: &Telemetry,
    stop: &AtomicBool,
    bypass: &AtomicBool,
    counters: &RtCounters,
) {
    let mut monitor_tx = monitor_tx;
    let mut sum = 0.0f64;
    let mut count = 0usize;
    let mut gate = 1.0_f32;
    let mut gate_target = 1.0_f32;
    let mut gate_tick = 0usize;
    while !stop.load(Ordering::Relaxed) {
        match post_rx.pop() {
            Ok(sample) => {
                gate_tick += 1;
                if gate_tick >= 480 {
                    gate_tick = 0;
                    gate_target = if bypass.load(Ordering::Relaxed)
                        || telemetry.vad_state.load(Ordering::Relaxed) != VAD_SILENCE
                    {
                        1.0
                    } else {
                        0.0
                    };
                }
                let coeff = if gate_target > gate {
                    1.0 / 240.0
                } else {
                    1.0 / 480.0
                };
                gate += (gate_target - gate) * coeff;
                let limited = soft_limit(sample) * gate;
                if render_tx.push(limited).is_err() {
                    counters.add_overruns(1);
                }
                if let Some(tx) = monitor_tx.as_mut() {
                    let _ = tx.push(limited);
                }
                sum += (limited as f64) * (limited as f64);
                count += 1;
                if count >= 480 {
                    let rms = (sum / count as f64).sqrt() as f32;
                    telemetry
                        .output_rms_bits
                        .store(rms.to_bits(), Ordering::Relaxed);
                    sum = 0.0;
                    count = 0;
                }
            }
            Err(_) => thread::yield_now(),
        }
    }
}

fn downsample(
    pipeline: &mut DspPipeline,
    input: &[f32; DSP_FRAME_SAMPLES],
    out: &mut [f32; 160],
) -> bool {
    pipeline.resampler().downsample_frame(input, out).is_ok()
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

fn soft_limit(sample: f32) -> f32 {
    let magnitude = sample.abs();
    if magnitude <= 0.9 {
        return sample;
    }
    let over = (magnitude - 0.9) / 0.08;
    let shaped = 0.9 + 0.08 * (1.0 - (-over).exp());
    sample.signum() * shaped
}

fn rms(samples: &[f32]) -> f32 {
    let mut sum = 0.0f32;
    for &sample in samples {
        sum += sample * sample;
    }
    (sum / samples.len() as f32).sqrt()
}

fn vad_byte(state: VadState) -> u8 {
    match state {
        VadState::Silence => 0,
        VadState::Speech => 1,
        VadState::Hangover => 2,
    }
}
