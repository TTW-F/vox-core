//! Official DeepFilterNet3 v0.5.6 runtime wrapper.
//!
//! The Cargo dependency is pinned to the official `deep_filter` git tag
//! `v0.5.6` with `default-features = false, features = ["tract"]`, so the
//! 7.98 MB model is loaded at runtime from the gitignored
//! `models/weights/deepfilternet3/` directory instead of being embedded in the
//! binary. No libclang, ONNX Runtime, or C toolchain is involved.

#![allow(unsafe_code)]

use std::path::{Path, PathBuf};

use df::tract::{DfParams, DfTract, RuntimeParams};
use ndarray::Array2;
use sha2::{Digest, Sha256};

use crate::error::DspError;
use crate::DSP_FRAME_SAMPLES;

/// SHA-256 of the official `DeepFilterNet3_onnx.tar.gz`.
const MODEL_SHA256: &str = "C94D91F70911001C946E0FABB4AA9ADC37045F45A03B56008CB0C8244CB63616";
const MODEL_FILE: &str = "DeepFilterNet3_onnx.tar.gz";
const MODEL_DIR: &str = "models/weights/deepfilternet3";

/// Preallocated DFN3 state. All `ndarray` buffers are created once in
/// [`Dfn3Stage::try_new`]; the per-frame path only copies samples and calls the
/// official model.
pub(crate) struct Dfn3Stage {
    model: DfTract,
    noisy: Array2<f32>,
    enhanced: Array2<f32>,
}

// SAFETY: `DfTract` contains `Rc`/`Box<dyn OpState>` internals from tract and
// is therefore not auto-`Send`, but this stage is constructed once, never
// cloned, and moved exclusively into the single DSP thread before first use.
// No reference-counted model tensor is shared with another thread; all `Rc`
// clones stay inside the owning stage and are dropped on the same thread.
unsafe impl Send for Dfn3Stage {}

impl Dfn3Stage {
    pub(crate) fn try_new() -> Result<Self, DspError> {
        let model_path = resolve_model_path().ok_or_else(|| {
            DspError::DenoiseInit(format!(
                "DeepFilterNet3 model not found under {MODEL_DIR}/{MODEL_FILE}; run scripts/fetch_dfn3_model.ps1"
            ))
        })?;
        verify_model_sha256(&model_path)?;

        let params = DfParams::new(model_path)
            .map_err(|err| DspError::DenoiseInit(format!("DFN3 model parse failed: {err}")))?;
        let runtime = RuntimeParams::default();
        let model = DfTract::new(params, &runtime)
            .map_err(|err| DspError::DenoiseInit(format!("DFN3 tract init failed: {err}")))?;
        if model.hop_size != DSP_FRAME_SAMPLES || model.sr != 48_000 {
            return Err(DspError::DenoiseInit(format!(
                "DFN3 frame mismatch: hop={} sr={}",
                model.hop_size, model.sr
            )));
        }

        Ok(Self {
            model,
            noisy: Array2::<f32>::zeros((1, DSP_FRAME_SAMPLES)),
            enhanced: Array2::<f32>::zeros((1, DSP_FRAME_SAMPLES)),
        })
    }

    /// Processes one 480-sample frame. Returns the local SNR mapped to a
    /// `[0.0, 1.0]` speech-likelihood for the existing VAD gate.
    pub(crate) fn process(
        &mut self,
        frame: &[f32; DSP_FRAME_SAMPLES],
        output: &mut [f32; DSP_FRAME_SAMPLES],
    ) -> f32 {
        for (i, sample) in frame.iter().enumerate() {
            self.noisy[[0, i]] = *sample;
        }
        let Ok(lsnr) = self
            .model
            .process(self.noisy.view(), self.enhanced.view_mut())
        else {
            output.copy_from_slice(frame);
            return 0.0;
        };
        for (i, out) in output.iter_mut().enumerate() {
            *out = self.enhanced[[0, i]];
        }
        // Local SNR is roughly [-15, 35] dB; 0.45 at ~7.5 dB matches the
        // existing VAD probability threshold.
        ((lsnr + 15.0) / 50.0).clamp(0.0, 1.0)
    }
}

fn resolve_model_path() -> Option<PathBuf> {
    if let Some(value) = std::env::var_os("VC_DFN3_MODEL_PATH") {
        let path = PathBuf::from(value);
        if path.is_file() {
            return Some(path);
        }
    }

    let mut roots = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            roots.push(parent.to_path_buf());
        }
    }

    for root in roots {
        for ancestor in root.ancestors().take(6) {
            let candidate = ancestor.join(MODEL_DIR).join(MODEL_FILE);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn verify_model_sha256(path: &Path) -> Result<(), DspError> {
    let bytes = std::fs::read(path).map_err(|err| {
        DspError::DenoiseInit(format!(
            "DFN3 model read failed at {}: {err}",
            path.display()
        ))
    })?;
    let digest = Sha256::digest(&bytes);
    let actual = format!("{digest:X}");
    if actual != MODEL_SHA256 {
        return Err(DspError::DenoiseInit(format!(
            "DFN3 model SHA-256 mismatch: expected {MODEL_SHA256}, got {actual}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Dfn3Stage;

    #[test]
    fn official_model_initializes_and_processes_one_frame() {
        let mut stage = Dfn3Stage::try_new().expect("official DFN3 model");
        let input = [0.1_f32; 480];
        let mut output = [0.0_f32; 480];
        let probability = stage.process(&input, &mut output);
        assert!((0.0..=1.0).contains(&probability));
        for sample in output {
            assert!(sample.is_finite());
        }
    }
}
