//! AI thread construction for `bench-loopback` (Bypass proxy or real MeanVC 2).

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

use rtrb::{Consumer, Producer};
use vc_audio_io::RtCounters;
use vc_dsp::RateConverter;
use vc_inference::{
    ConverterOptions, MeanVc2OnnxConverter, MeanVc2Options, MeanVc2Paths, OnnxStreamingConverter,
    VoiceConverter,
};

use crate::pipeline::{run_ai, AiContext, Sola16k};

pub(crate) struct AiSpawnArgs {
    pub model: Option<String>,
    pub meanvc2_dir: Option<String>,
    pub speaker_bin: Option<String>,
    pub meanvc2_model: String,
}

pub(crate) fn spawn_ai(
    args: AiSpawnArgs,
    mut rx: Consumer<f32>,
    mut tx: Producer<f32>,
    stop: Arc<AtomicBool>,
    fault: Arc<AtomicBool>,
    counters: Arc<RtCounters>,
    ai_chunks: Arc<std::sync::atomic::AtomicU32>,
) -> std::io::Result<thread::JoinHandle<()>> {
    thread::Builder::new()
        .name("bench-ai".to_string())
        .spawn(move || {
            let options = ConverterOptions {
                max_threads: 2,
                pin_efficiency_cores: true,
            };
            let mut converter: Box<dyn VoiceConverter + Send> = if let Some(dir) = args.meanvc2_dir
            {
                match build_meanvc2(&dir, &args.meanvc2_model, args.speaker_bin.as_deref()) {
                    Ok(converter) => converter,
                    Err(error) => {
                        println!("bench-loopback MeanVC2 construction failed: {error}");
                        fault.store(true, Ordering::Relaxed);
                        return;
                    }
                }
            } else {
                let Some(model) = args.model.as_deref() else {
                    println!("bench-loopback needs --ai-model or --meanvc2-dir");
                    fault.store(true, Ordering::Relaxed);
                    return;
                };
                match OnnxStreamingConverter::new(Path::new(model), &options) {
                    Ok(converter) => Box::new(converter),
                    Err(error) => {
                        println!("bench-loopback AI construction failed: {error}");
                        fault.store(true, Ordering::Relaxed);
                        return;
                    }
                }
            };
            let mut resampler = match RateConverter::new() {
                Ok(resampler) => resampler,
                Err(error) => {
                    println!("bench-loopback AI resampler failed: {error}");
                    fault.store(true, Ordering::Relaxed);
                    return;
                }
            };
            let mut sola = Sola16k::new();
            run_ai(AiContext {
                ai_rx: &mut rx,
                post_tx: &mut tx,
                converter: converter.as_mut(),
                resampler: &mut resampler,
                sola: &mut sola,
                stop: &stop,
                fault: &fault,
                counters: &counters,
                infer_chunks: &ai_chunks,
            });
        })
}

fn build_meanvc2(
    dir: &str,
    model: &str,
    speaker_bin: Option<&str>,
) -> Result<Box<dyn VoiceConverter + Send>, String> {
    let stages = if model == "120ms" {
        vec![
            Path::new(dir).join("dit_120ms_stream_s0.onnx"),
            Path::new(dir).join("dit_120ms_stream_s1.onnx"),
            Path::new(dir).join("dit_120ms_stream_s2.onnx"),
        ]
    } else {
        vec![
            Path::new(dir).join("dit_40ms_stream_s0.onnx"),
            Path::new(dir).join("dit_40ms_stream_s1.onnx"),
            Path::new(dir).join("dit_40ms_stream_s2.onnx"),
        ]
    };
    let paths = MeanVc2Paths {
        asr: Path::new(dir).join(if model == "120ms" {
            "fastu2pp_120ms.onnx"
        } else {
            "fastu2pp_40ms.onnx"
        }),
        dit_first: Path::new(dir).join(format!("dit_{model}_first.onnx")),
        dit_stages: stages,
        vocos: Path::new(dir).join(format!("vocos_head_{model}.onnx")),
    };
    let options = MeanVc2Options {
        max_threads: 4,
        pin_efficiency_cores: false,
        chunk_frames: if model == "120ms" { 12 } else { 4 },
    };
    let mut converter = MeanVc2OnnxConverter::new(&paths, &options).map_err(|e| e.to_string())?;
    let Some(speaker_bin) = speaker_bin else {
        return Err("MeanVC2 needs --speaker-bin".to_string());
    };
    let raw = std::fs::read(speaker_bin).map_err(|e| e.to_string())?;
    let embedding: Vec<f32> = raw
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    converter
        .set_speaker_embedding(&embedding)
        .map_err(|e| e.to_string())?;
    Ok(Box::new(converter))
}
