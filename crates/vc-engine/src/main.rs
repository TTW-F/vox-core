//! `vc-engine` — headless real-time voice engine daemon (P0-00 skeleton).
//!
//! This batch only answers `--version`; audio capture, the named-pipe server
//! and the inference host are wired in M1–M3.

use std::process::ExitCode;

/// Version banner printed on `--version`.
const VERSION_LINE: &str = concat!("vc-engine ", env!("CARGO_PKG_VERSION"));

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some("--version") | Some("-V") => {
            println!("{VERSION_LINE}");
            ExitCode::SUCCESS
        }
        Some(unknown) => {
            eprintln!("vc-engine: unknown argument `{unknown}`");
            eprintln!("usage: vc-engine [--version]");
            ExitCode::from(2)
        }
        None => {
            println!("{VERSION_LINE}");
            ExitCode::SUCCESS
        }
    }
}

#[cfg(test)]
mod tests {
    use super::VERSION_LINE;

    #[test]
    fn version_line_carries_binary_name_and_semver() {
        assert!(VERSION_LINE.starts_with("vc-engine "));
        assert!(VERSION_LINE.contains('.'));
    }
}
