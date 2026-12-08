//! Error type for the W1-C inference lane.
//!
//! Production code never panics; every fallible path returns [`InferenceError`]
//! and propagates it with `?`. The frozen clippy floor denies `unwrap`, `expect`,
//! `panic!`, `todo!`, `unimplemented!` and `dbg!`, so there is no hidden panic
//! surface in this crate.

use thiserror::Error;

/// Failure reported by the streaming inference runtime.
#[derive(Debug, Error)]
pub enum InferenceError {
    /// ONNX Runtime session creation or inference failed.
    #[error("ONNX Runtime failure: {0}")]
    Ort(String),

    /// CPU affinity discovery or pinning failed.
    #[error("CPU affinity failure: {0}")]
    Affinity(String),

    /// Environment initialization failed (only one ORT environment per process).
    #[error("ORT environment initialization failed: {0}")]
    EnvInit(String),

    /// A converter input did not match the frozen chunk / embedding contract.
    #[error("invalid inference input: {0}")]
    InvalidInput(&'static str),

    /// The requested model file could not be found.
    #[error("model file not found: {0}")]
    ModelMissing(String),
}

impl From<ort::Error> for InferenceError {
    fn from(value: ort::Error) -> Self {
        Self::Ort(value.to_string())
    }
}
