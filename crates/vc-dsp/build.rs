//! Builds the vendored RNNoise 0.2 fallback engine when the
//! `rnnoise-fallback` feature is enabled.
//!
//! The default denoiser is DeepFilterNet3, built from the pinned official git
//! dependency in `Cargo.toml`; its model is loaded at runtime from the
//! gitignored `models/weights/deepfilternet3/` directory. RNNoise is retained
//! as an explicit fallback and is never required for a default build.

#![allow(clippy::panic)]

use std::env;
use std::path::PathBuf;

const COMMON_C_FILES: &[&str] = &[
    "denoise.c",
    "rnn.c",
    "pitch.c",
    "kiss_fft.c",
    "celt_lpc.c",
    "nnet.c",
    "nnet_default.c",
    "parse_lpcnet_weights.c",
    "rnnoise_tables.c",
];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    if env::var_os("CARGO_FEATURE_RNNOISE_FALLBACK").is_none() {
        return;
    }

    let manifest = env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let source = manifest.join("third_party/rnnoise");
    let model_dir = manifest.join("../../models/weights/rnnoise2");
    let model_c = model_dir.join("rnnoise_data.c");

    if !model_c.is_file() {
        panic!(
            "RNNoise 0.2 fallback model missing at {}. Run `powershell -ExecutionPolicy Bypass -File scripts/fetch_rnnoise2_model.ps1` from the repository root; weights are intentionally not committed.",
            model_c.display()
        );
    }

    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let is_x86_64 = target_arch == "x86_64";

    let mut build = cc::Build::new();
    build
        .include(source.join("include"))
        .include(source.join("src"))
        .include(&model_dir)
        .define("DISABLE_DEBUG_FLOAT", None)
        .warnings(false);

    if is_x86_64 {
        build.define("RNN_ENABLE_X86_RTCD", None);
        build.define("OPUS_X86_MAY_HAVE_AVX2", None);
        // MSVC does not define __SSE4_1__ even under /arch:AVX2, while
        // x86_dnn_map.c always references the SSE4.1 fallback symbols.
        build.define("__SSE4_1__", None);
        build.flag_if_supported("/arch:AVX2");
        build.flag_if_supported("-mavx2");
        for file in [
            "x86/nnet_avx2.c",
            "x86/nnet_sse4_1.c",
            "x86/x86_dnn_map.c",
            "x86/x86cpu.c",
        ] {
            build.file(source.join("src").join(file));
        }
    }

    for file in COMMON_C_FILES {
        build.file(source.join("src").join(file));
    }
    build.file(&model_c);
    build.compile("rnnoise");

    println!("cargo:rerun-if-changed={}", source.display());
    println!("cargo:rerun-if-changed={}", model_c.display());
    println!(
        "cargo:rerun-if-changed={}",
        model_dir.join("rnnoise_data.h").display()
    );
    println!(
        "cargo:rustc-env=VC_RNNOISE_AVX2={}",
        if is_x86_64 { "1" } else { "0" }
    );
}
