//! Streaming inference host (skeleton only in P0-00).
//!
//! Model download, the ONNX runtime and quantization land in M2; P0-00 admits
//! no inference dependency and only freezes the backend contract.

#![forbid(unsafe_code)]

/// Backend families fixed by the architecture decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendKind {
    /// MeanVC 2 quantized streaming graph (primary backend).
    MeanVc2,
    /// LLVC low-latency graph (fallback backend).
    Llvc,
}

impl BackendKind {
    /// Model file stem expected under `models/`.
    pub const fn model_stem(self) -> &'static str {
        match self {
            Self::MeanVc2 => "meanvc2-int8",
            Self::Llvc => "llvc-fp16",
        }
    }
}

/// Lifecycle of a loaded streaming graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotState {
    /// Nothing loaded.
    Unloaded = 0,
    /// Graph mapped, warm-up frames still running.
    Warming = 1,
    /// Ready to accept real-time frames.
    Ready = 2,
}

impl SlotState {
    /// Stable code carried in status frames.
    pub const fn code(self) -> u8 {
        self as u8
    }
}

#[cfg(test)]
mod tests {
    use super::{BackendKind, SlotState};

    #[test]
    fn backend_stems_are_stable() {
        assert_eq!(BackendKind::MeanVc2.model_stem(), "meanvc2-int8");
        assert_eq!(BackendKind::Llvc.model_stem(), "llvc-fp16");
    }

    #[test]
    fn slot_codes_are_stable() {
        assert_eq!(SlotState::Unloaded.code(), 0);
        assert_eq!(SlotState::Warming.code(), 1);
        assert_eq!(SlotState::Ready.code(), 2);
    }
}
