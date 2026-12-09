//! Offline probe for the MeanVC 2 Rust converter.
//!
//! Usage:
//!   cargo run -p vc-inference --release --example probe_meanvc2 -- \
//!     --dir bench/reports/meanvc2_onnx --model 40ms \
//!     --speaker bench/reports/meanvc2_demo/speaker_bins/00019809_00000001.f32bin \
//!     --in bench/reports/meanvc2_demo/raw/Source__400006.f32 \
//!     --out bench/reports/meanvc2_rust_40ms.f32 --threads 2

use std::path::PathBuf;
use std::time::Instant;

use vc_inference::{MeanVc2OnnxConverter, MeanVc2Options, MeanVc2Paths, VoiceConverter};

fn arg(name: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|value| value == name)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

fn main() -> Result<(), String> {
    let dir = PathBuf::from(arg("--dir").ok_or("missing --dir")?);
    let model = arg("--model").unwrap_or_else(|| "40ms".to_string());
    let speaker = PathBuf::from(arg("--speaker").ok_or("missing --speaker")?);
    let input = PathBuf::from(arg("--in").ok_or("missing --in")?);
    let output = PathBuf::from(arg("--out").ok_or("missing --out")?);
    let threads: usize = arg("--threads").and_then(|v| v.parse().ok()).unwrap_or(2);
    let repeat: usize = arg("--repeat").and_then(|v| v.parse().ok()).unwrap_or(1);

    let stages = if model == "120ms" {
        vec![
            dir.join("dit_120ms_stream_s0.onnx"),
            dir.join("dit_120ms_stream_s1.onnx"),
            dir.join("dit_120ms_stream_s2.onnx"),
        ]
    } else {
        vec![
            dir.join("dit_40ms_stream_s0.onnx"),
            dir.join("dit_40ms_stream_s1.onnx"),
            dir.join("dit_40ms_stream_s2.onnx"),
        ]
    };
    let paths = MeanVc2Paths {
        asr: dir.join(if model == "120ms" {
            "fastu2pp_120ms.onnx"
        } else {
            "fastu2pp_40ms.onnx"
        }),
        dit_first: dir.join(format!("dit_{model}_first.onnx")),
        dit_stages: stages,
        vocos: dir.join(format!("vocos_head_{model}.onnx")),
    };
    let options = MeanVc2Options {
        max_threads: threads,
        pin_efficiency_cores: true,
        chunk_frames: if model == "120ms" { 12 } else { 4 },
    };
    let mut converter = MeanVc2OnnxConverter::new(&paths, &options).map_err(|e| e.to_string())?;
    let spk = std::fs::read(&speaker).map_err(|e| e.to_string())?;
    let spk = spk
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect::<Vec<_>>();
    converter
        .set_speaker_embedding(&spk)
        .map_err(|e| e.to_string())?;
    let switch_start = Instant::now();
    for _ in 0..10 {
        converter
            .set_speaker_embedding(&spk)
            .map_err(|e| e.to_string())?;
    }
    println!(
        "switch_10_ms={:.3}",
        switch_start.elapsed().as_secs_f64() * 1000.0
    );

    let raw = std::fs::read(&input).map_err(|e| e.to_string())?;
    let samples = raw
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect::<Vec<_>>();
    let chunk = converter.chunk_samples();
    let mut out = Vec::with_capacity(samples.len());
    let mut buf = vec![0.0_f32; chunk];
    let mut latencies = Vec::new();
    let start = Instant::now();
    for _ in 0..repeat {
        for block in samples.chunks(chunk) {
            let mut input_block = vec![0.0_f32; chunk];
            input_block[..block.len()].copy_from_slice(block);
            let t = Instant::now();
            converter
                .process_chunk(&input_block, &mut buf)
                .map_err(|e| e.to_string())?;
            latencies.push(t.elapsed().as_secs_f32() * 1000.0);
            out.extend_from_slice(&buf);
        }
    }
    let elapsed = start.elapsed().as_secs_f32();
    latencies.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p50 = latencies[latencies.len() / 2];
    let p95 = latencies[(latencies.len() * 95) / 100];
    let p99 = latencies[(latencies.len() * 99) / 100];
    let bytes: Vec<u8> = out.iter().flat_map(|v| v.to_le_bytes()).collect();
    std::fs::write(&output, bytes).map_err(|e| e.to_string())?;
    println!(
        "model={model} threads={threads} samples={} chunks={} elapsed_s={elapsed:.4} rtf={:.4} p50_ms={p50:.3} p95_ms={p95:.3} p99_ms={p99:.3} max_ms={:.3}",
        samples.len(),
        latencies.len(),
        elapsed / (samples.len() as f32 * repeat as f32 / 16000.0),
        latencies[latencies.len() - 1]
    );
    Ok(())
}
