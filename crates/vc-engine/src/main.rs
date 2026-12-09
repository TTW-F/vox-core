//! `vc-engine` command-line entry point.
//!
//! Subcommands:
//! - `devices`: list active WASAPI capture / render endpoints.
//! - `bench-dsp --seconds N`: full 48 kHz DSP chain throughput.
//! - `bench-loopback [--device SUBSTR] [--pulses N] [--no-denoise]`: real pipeline + WASAPI loopback.
//! - `bench-infer [--chunks N] [--proxy-onnx PATH]`: ORT CPU inference on E-Cores.

mod bench_ai;
mod bench_dsp;
mod bench_infer;
mod bench_loopback;
mod bench_speech;
mod bench_stats;
mod daemon;
mod devices;
mod dsp_cell;
mod pipe;
mod pipeline;
mod runtime;
mod wire;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let command = args.get(1).map(String::as_str).unwrap_or("help");

    match command {
        "daemon" => daemon::run(&args[2..]),
        "devices" => {
            devices::print_devices();
            ExitCode::SUCCESS
        }
        "bench-dsp" => {
            let seconds = parse_u64(&args, "--seconds").unwrap_or(10);
            ExitCode::from(bench_dsp::run(seconds) as u8)
        }
        "bench-loopback" => {
            let device = parse_value(&args, "--device");
            let pulses = parse_u64(&args, "--pulses").unwrap_or(20) as usize;
            let ai_model = parse_value(&args, "--ai-model");
            let denoise = !args.iter().any(|arg| arg == "--no-denoise");
            let meanvc2_dir = parse_value(&args, "--meanvc2-dir");
            let speaker_bin = parse_value(&args, "--speaker-bin");
            let meanvc2_model = parse_value(&args, "--meanvc2-model");
            ExitCode::from(bench_loopback::run(
                device.as_deref(),
                pulses,
                ai_model.as_deref(),
                denoise,
                meanvc2_dir.as_deref(),
                speaker_bin.as_deref(),
                meanvc2_model.as_deref(),
            ) as u8)
        }
        "bench-infer" => {
            let chunks = parse_u64(&args, "--chunks").unwrap_or(200) as usize;
            let proxy = parse_value(&args, "--proxy-onnx");
            ExitCode::from(bench_infer::run(chunks, proxy.as_deref()) as u8)
        }
        "bench-speech" => {
            let source = parse_value(&args, "--source");
            let out = parse_value(&args, "--out");
            let (Some(source), Some(out)) = (source, out) else {
                println!("bench-speech requires --source <f32> --out <wav>");
                return ExitCode::FAILURE;
            };
            let device = parse_value(&args, "--device");
            let seconds = parse_u64(&args, "--seconds").unwrap_or(300);
            let denoise = !args.iter().any(|arg| arg == "--no-denoise");
            let meanvc2_dir = parse_value(&args, "--meanvc2-dir");
            let speaker_bin = parse_value(&args, "--speaker-bin");
            let meanvc2_model = parse_value(&args, "--meanvc2-model")
                .unwrap_or_else(|| "120ms".to_string());
            ExitCode::from(
                bench_speech::run(bench_speech::SpeechArgs {
                    device_substr: device.as_deref(),
                    source_f32: &source,
                    seconds,
                    out_wav: &out,
                    denoise,
                    meanvc2_dir: meanvc2_dir.as_deref(),
                    speaker_bin: speaker_bin.as_deref(),
                    meanvc2_model: &meanvc2_model,
                }) as u8,
            )
        }
        _ => {
            println!("vc-engine {}", env!("CARGO_PKG_VERSION"));
            println!("usage:");
            println!("  vc-engine daemon [--input <name|id>] [--output <name|id>] [--monitor <name|id>] [--selftest]");
            println!("  vc-engine devices");
            println!("  vc-engine bench-dsp --seconds 10");
            println!(
                "  vc-engine bench-loopback [--device <substr>] [--pulses 20] [--no-denoise] [--ai-model <onnx>] [--meanvc2-dir <dir> --speaker-bin <f32bin> --meanvc2-model 120ms]"
            );
            println!("  vc-engine bench-infer [--chunks 200] [--proxy-onnx <path>]");
            println!("  vc-engine bench-speech --source <f32> --out <wav> [--seconds 300] [--device <substr>] [--no-denoise] [--meanvc2-dir <dir> --speaker-bin <f32bin> --meanvc2-model 120ms]");
            ExitCode::SUCCESS
        }
    }
}

fn parse_value(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|arg| arg == flag)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

fn parse_u64(args: &[String], flag: &str) -> Option<u64> {
    parse_value(args, flag).and_then(|value| value.parse().ok())
}
