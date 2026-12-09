//! Low-level ONNX session, tensor and buffer helpers for the MeanVC 2 engine.

use std::path::Path;

use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::TensorRef;

use crate::InferenceError;

pub(crate) const BN_DIM: usize = 256;
pub(crate) const MEL_DIM: usize = 80;

pub(crate) fn build_session(
    env: &ort::environment::Environment,
    path: &Path,
    threads: usize,
) -> Result<Session, InferenceError> {
    let mut builder = Session::builder(env)?
        .with_intra_threads(threads)
        .map_err(|e| InferenceError::Ort(e.to_string()))?
        .with_inter_threads(1)
        .map_err(|e| InferenceError::Ort(e.to_string()))?
        .with_optimization_level(GraphOptimizationLevel::All)
        .map_err(|e| InferenceError::Ort(e.to_string()))?
        .with_memory_pattern(false)
        .map_err(|e| InferenceError::Ort(e.to_string()))?
        .with_no_environment_execution_providers()
        .map_err(|e| InferenceError::Ort(e.to_string()))?;
    builder
        .commit_from_file(path)
        .map_err(|e| InferenceError::Ort(e.to_string()))
}

pub(crate) fn cache_ref(data: &[f32]) -> Result<TensorRef<'_, f32>, String> {
    let len = data.len() / (2 * 64);
    TensorRef::from_array_view(([1usize, 2, len, 64], data)).map_err(|e| e.to_string())
}

pub(crate) fn extract_vec(
    outputs: &ort::session::SessionOutputs<'_>,
    name: &str,
    expected: usize,
) -> Result<Vec<f32>, String> {
    let value = outputs
        .get(name)
        .ok_or_else(|| format!("missing output {name}"))?;
    let (_, data) = value
        .try_extract_tensor::<f32>()
        .map_err(|e| e.to_string())?;
    if data.len() < expected {
        return Err(format!("output {name} shorter than {expected}"));
    }
    Ok(data[..expected].to_vec())
}

pub(crate) fn extract_all(
    outputs: &ort::session::SessionOutputs<'_>,
    name: &str,
) -> Result<Vec<f32>, String> {
    let value = outputs
        .get(name)
        .ok_or_else(|| format!("missing output {name}"))?;
    let (_, data) = value
        .try_extract_tensor::<f32>()
        .map_err(|e| e.to_string())?;
    Ok(data.to_vec())
}

pub(crate) fn flatten_fbank(frames: &[[f32; MEL_DIM]]) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames.len() * MEL_DIM);
    for frame in frames {
        out.extend_from_slice(frame);
    }
    out
}

pub(crate) fn flatten_cond(cond: &[[f32; BN_DIM]]) -> Vec<f32> {
    let mut out = Vec::with_capacity(cond.len() * BN_DIM);
    for frame in cond {
        out.extend_from_slice(frame);
    }
    out
}

pub(crate) fn mel_from_x(x: &[f32], frames: usize) -> Vec<f32> {
    let mut mel = vec![0.0_f32; MEL_DIM * frames];
    for f in 0..frames {
        for m in 0..MEL_DIM {
            mel[m * frames + f] = x[f * MEL_DIM + m];
        }
    }
    mel
}

pub(crate) fn fill_noise(out: &mut [f32], seed: u64) {
    let mut state = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
    for value in out {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let u1 = (((state >> 40) as f32) + 0.5) / (1u64 << 24) as f32;
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let u2 = ((state >> 40) as f32) / (1u64 << 24) as f32;
        let radius = (-2.0 * u1.ln()).sqrt();
        *value = radius * (2.0 * std::f32::consts::PI * u2).cos();
    }
}

pub(crate) fn interpolate_16(input: &[[f32; BN_DIM]]) -> Vec<[f32; BN_DIM]> {
    let n = input.len();
    let out_n = 17;
    let mut out = vec![[0.0_f32; BN_DIM]; out_n];
    for (j, slot) in out.iter_mut().enumerate() {
        let pos = j as f32 * (n - 1) as f32 / (out_n - 1) as f32;
        let low = pos.floor() as usize;
        let high = (low + 1).min(n - 1);
        let frac = pos - low as f32;
        for m in 0..BN_DIM {
            slot[m] = input[low][m] * (1.0 - frac) + input[high][m] * frac;
        }
    }
    out[1..].to_vec()
}
