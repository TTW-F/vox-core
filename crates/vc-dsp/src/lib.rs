//! Pure-Rust DSP effect chain (skeleton only in P0-00).
//!
//! Zero-allocation effect kernels land in M1; P0-00 pins the real-time
//! discipline reference module that the gate checks.

#![forbid(unsafe_code)]

pub mod rt_guard;

/// Effect slots reserved by the M1 pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectSlot {
    /// Noise suppression stage.
    Denoise,
    /// Pitch / formant shift stage.
    VoicePrint,
    /// Output limiter stage.
    Limiter,
}

impl EffectSlot {
    /// Stable ordinal used by preset serialization.
    pub const fn ordinal(self) -> u8 {
        match self {
            Self::Denoise => 0,
            Self::VoicePrint => 1,
            Self::Limiter => 2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::EffectSlot;

    #[test]
    fn slots_keep_stable_order() {
        assert_eq!(EffectSlot::Denoise.ordinal(), 0);
        assert_eq!(EffectSlot::VoicePrint.ordinal(), 1);
        assert_eq!(EffectSlot::Limiter.ordinal(), 2);
    }
}
