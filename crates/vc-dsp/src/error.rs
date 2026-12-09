//! Error type for the DSP chain.
//!
//! Construction-time failures (resampler setup) are reported here; the
//! per-frame real-time path never returns an error and never allocates.

/// DSP construction or processing failure.
#[derive(Debug, thiserror::Error)]
pub enum DspError {
    /// Resampler could not be created for the requested sample rates.
    #[error("resampler construction failed: {0}")]
    ResampleConstruction(#[from] rubato::ResamplerConstructionError),

    /// Resampling a chunk failed.
    #[error("resample failed: {0}")]
    Resample(#[from] rubato::ResampleError),

    /// Adapter backing buffer has the wrong dimensions.
    #[error("buffer adapter dimensions: {0}")]
    AdapterSize(#[from] rubato::audioadapter_buffers::SizeError),

    /// Resampler produced an unexpected number of output frames.
    #[error("resample frame count mismatch: expected {expected}, got {actual}")]
    FrameCount { expected: usize, actual: usize },

    /// Denoise backend could not initialize (DFN3 model missing/corrupt, or
    /// RNNoise fallback unavailable).
    #[error("denoise initialization failed: {0}")]
    DenoiseInit(String),
}
