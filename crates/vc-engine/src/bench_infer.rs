//! `bench-infer`: ONNX Runtime pure-CPU inference benchmark on the pinned
//! efficiency-core thread.
//!
//! The converter is constructed on the calling thread, which is the thread that
//! `vc_inference::affinity::pin_inference_thread` pins. The benchmark prints the
//! real `EfficiencyClass` diagnostics, asserts zero registered execution
//! providers, then runs `--chunks` 40 ms streaming chunks plus ten embedding
//! hot-swaps. When `--proxy-onnx` points at the generated 18M-parameter model,
//! the same path is exercised and explicitly labelled as a proxy.

use std::path::PathBuf;
use std::time::Instant;

use vc_inference::{ConverterOptions, OnnxStreamingConverter, EMBEDDING_DIM};
use vc_protocol::VoiceConverter;

const WARMUP_CHUNKS: usize = 20;

pub fn run(chunks: usize, proxy: Option<&str>) -> i32 {
    let chunks = chunks.clamp(1, 5_000);
    let model = proxy
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("bench/reports/synthetic_stream.onnx"));

    if !model.exists() {
        println!(
            "bench-infer model missing: {} (run models/scripts/gen_synthetic_stream_onnx.py)",
            model.display()
        );
        return 1;
    }

    let options = ConverterOptions {
        max_threads: 2,
        pin_efficiency_cores: true,
    };
    let mut converter = match OnnxStreamingConverter::new(&model, &options) {
        Ok(converter) => converter,
        Err(error) => {
            println!("bench-infer construction failed: {error}");
            return 1;
        }
    };

    if let Some(diag) = converter.affinity() {
        println!(
            "bench-infer affinity logical={} process_mask=0x{:x} system_mask=0x{:x} efficiency_classes={:?} selected_class={} pinned_indices={:?} affinity_mask=0x{:x} previous_mask=0x{:x} applied={} heuristic={} note={}",
            diag.logical_processors,
            diag.process_mask,
            diag.system_mask,
            diag.efficiency_classes,
            diag.selected_efficiency_class,
            diag.pinned_indices,
            diag.affinity_mask,
            diag.previous_mask,
            diag.applied,
            diag.heuristic,
            diag.note
        );
    }
    let registered = converter.registered_provider_count();
    println!(
        "bench-infer registered_execution_providers={registered} (expected 0, CPU EP only) threads={}",
        converter.threads()
    );
    if registered != 0 {
        println!("bench-infer FAIL: a GPU execution provider is registered");
        return 1;
    }

    let mut input = [0.0f32; 640];
    let mut output = [0.0f32; 640];
    for warm in 0..WARMUP_CHUNKS {
        fill_chunk(warm, &mut input);
        if converter.process_chunk(&input, &mut output).is_err() {
            println!("bench-infer warm-up chunk failed");
            return 1;
        }
    }

    let mut times_us: Vec<f64> = Vec::with_capacity(chunks);
    for chunk in 0..chunks {
        fill_chunk(chunk + WARMUP_CHUNKS, &mut input);
        let started = Instant::now();
        if let Err(error) = converter.process_chunk(&input, &mut output) {
            println!("bench-infer chunk {chunk} failed: {error}");
            return 1;
        }
        times_us.push(started.elapsed().as_secs_f64() * 1000.0);
    }

    times_us.sort_by(f64::total_cmp);
    let mean_ms = times_us.iter().sum::<f64>() / times_us.len() as f64;
    let p50 = percentile(&times_us, 50.0);
    let p99 = percentile(&times_us, 99.0);
    let chunk_ms = 640.0 * 1000.0 / 16_000.0;
    let rtf = mean_ms / chunk_ms;

    let mut embedding = [0.0f32; EMBEDDING_DIM];
    let mut swap_us: Vec<f64> = Vec::with_capacity(10);
    for i in 0..10 {
        for (idx, value) in embedding.iter_mut().enumerate() {
            *value = ((i + idx) as f32 * 0.01).sin() * 0.1;
        }
        let started = Instant::now();
        if let Err(error) = converter.set_speaker_embedding(&embedding) {
            println!("bench-infer embedding swap failed: {error}");
            return 1;
        }
        swap_us.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    let swap_mean_us = swap_us.iter().sum::<f64>() / swap_us.len() as f64;
    let stats = converter.stats();

    let label = proxy
        .map(|_| "18M-Causal-Proxy")
        .unwrap_or("synthetic-stream");
    println!(
        "bench-infer model={} label={label} chunks={} chunk_ms={chunk_ms:.3} mean_ms={mean_ms:.4} p50_ms={p50:.4} p99_ms={p99:.4} rtf={rtf:.5} stats_avg_ms={:.4} stats_p99_max_ms={:.4} embedding_swap_mean_us={swap_mean_us:.3}",
        model.display(),
        stats.chunks_processed,
        stats.avg_infer_ms,
        stats.p99_infer_ms
    );
    if mean_ms <= 0.0 {
        println!("bench-infer FAIL: zero elapsed time reported");
        return 1;
    }
    0
}

fn fill_chunk(seed: usize, chunk: &mut [f32; 640]) {
    for (idx, sample) in chunk.iter_mut().enumerate() {
        let t = (seed * 640 + idx) as f32 / 16_000.0;
        *sample = (t * 180.0 * 2.0 * core::f32::consts::PI).sin() * 0.25;
    }
}

fn percentile(sorted: &[f64], rank: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let position = (sorted.len() as f64 * rank / 100.0).ceil() as usize;
    let position = position.max(1).min(sorted.len());
    sorted[position - 1]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentile_handles_empty_and_single() {
        assert_eq!(percentile(&[], 99.0), 0.0);
        assert_eq!(percentile(&[3.5], 99.0), 3.5);
    }
}
