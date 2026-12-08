//! Capture / playback endpoint layer (skeleton only in P0-00).
//!
//! Real WASAPI capture and virtual-cable routing land in M1; this crate
//! currently exposes the real-time discipline reference module only.

#![forbid(unsafe_code)]

pub mod rt_guard;

/// Endpoint direction as seen by the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndpointKind {
    /// Microphone or virtual capture device.
    Capture,
    /// Speaker or virtual playback device.
    Playback,
}

impl EndpointKind {
    /// Stable tag used in logs and named-pipe payloads.
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Capture => "capture",
            Self::Playback => "playback",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::EndpointKind;

    #[test]
    fn endpoint_tags_are_stable() {
        assert_eq!(EndpointKind::Capture.tag(), "capture");
        assert_eq!(EndpointKind::Playback.tag(), "playback");
    }
}
