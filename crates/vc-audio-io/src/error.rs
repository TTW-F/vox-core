//! Error type shared by the audio I/O layer.

/// Failure reported by device enumeration or stream setup / control.
#[derive(Debug, thiserror::Error)]
pub enum AudioIoError {
    /// A cpal backend call failed.
    #[error("audio backend failure: {0}")]
    Backend(String),

    /// No active endpoint matched the requested stable id.
    #[error("audio device not found: {0}")]
    DeviceNotFound(String),

    /// The endpoint mix format cannot be consumed by this lane.
    #[error("unsupported endpoint format: {0}")]
    Format(String),

    /// The stream failed to initialize or run.
    #[error("audio stream failure: {0}")]
    Stream(String),

    /// The resampler could not be constructed or process a chunk.
    #[error("resampler failure: {0}")]
    Resample(String),
}

impl AudioIoError {
    /// Ad-hoc stream failure without touching a hot path.
    pub fn stream(message: &str) -> Self {
        Self::Stream(message.to_string())
    }

    pub(crate) fn format(message: impl Into<String>) -> Self {
        Self::Format(message.into())
    }

    pub(crate) fn resample(message: &str) -> Self {
        Self::Resample(message.to_string())
    }
}

impl From<cpal::Error> for AudioIoError {
    fn from(value: cpal::Error) -> Self {
        Self::Backend(value.to_string())
    }
}

impl From<rubato::ResamplerConstructionError> for AudioIoError {
    fn from(value: rubato::ResamplerConstructionError) -> Self {
        Self::Resample(value.to_string())
    }
}

impl From<rubato::ResampleError> for AudioIoError {
    fn from(value: rubato::ResampleError) -> Self {
        Self::Resample(value.to_string())
    }
}

impl From<std::io::Error> for AudioIoError {
    fn from(value: std::io::Error) -> Self {
        Self::Stream(value.to_string())
    }
}
