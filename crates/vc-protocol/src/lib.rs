//! Transport-agnostic message contract between `vc-engine` and the Tauri shell.
//!
//! P0-00 freezes only the shape of the handshake; the named-pipe transport and
//! streaming payloads arrive in M3.

/// Commands the UI may push down the control channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum EngineCommand {
    /// Liveness probe, answered with [`EngineInfo`].
    Ping = 1,
    /// Switch the active voice profile by stable id.
    SetProfile = 2,
    /// Ask the engine to release audio endpoints and exit.
    Shutdown = 3,
}

impl EngineCommand {
    /// Wire code carried in the pipe frame header.
    pub const fn code(self) -> u8 {
        self as u8
    }
}

/// Static capabilities reported once during handshake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineInfo {
    /// Protocol revision; bumped on any frame-layout change.
    pub protocol_version: u16,
    /// Always `true`: inference is CPU-only by invariant.
    pub cpu_only: bool,
}

impl EngineInfo {
    /// Baseline handshake payload for the current protocol revision.
    pub const fn bootstrap() -> Self {
        Self {
            protocol_version: 1,
            cpu_only: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{EngineCommand, EngineInfo};

    #[test]
    fn command_codes_are_stable() {
        assert_eq!(EngineCommand::Ping.code(), 1);
        assert_eq!(EngineCommand::SetProfile.code(), 2);
        assert_eq!(EngineCommand::Shutdown.code(), 3);
    }

    #[test]
    fn bootstrap_reports_revision_one() {
        let expected = EngineInfo {
            protocol_version: 1,
            cpu_only: true,
        };
        assert_eq!(EngineInfo::bootstrap(), expected);
    }
}
