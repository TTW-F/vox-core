//! Routing policy and persisted route storage.
//!
//! Two rules only:
//! 1. Any capture / loopback endpoint may feed any render endpoint.
//! 2. The exact same loopback endpoint feeding itself is rejected because it
//!    is a mathematically guaranteed digital feedback loop.

use std::path::PathBuf;

use vc_audio_io::{AudioEndpointInfo, EndpointFlow};

use super::{Daemon, STATE_STOPPED};
use crate::wire::{WireErr, WireRouting};
use std::sync::atomic::Ordering;

pub(super) fn routing_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|dir| PathBuf::from(dir).join("vox-core").join("routing.json"))
}

pub(super) fn validate_route(
    input: &AudioEndpointInfo,
    output: &AudioEndpointInfo,
) -> Result<(), WireErr> {
    if !matches!(input.flow, EndpointFlow::Capture | EndpointFlow::Loopback) {
        return Err(WireErr::new(
            "INPUT_NOT_FOUND",
            format!("设备 {} 不是合法的音频输入源", input.id),
        ));
    }
    if output.flow != EndpointFlow::Render {
        return Err(WireErr::new(
            "OUTPUT_NOT_FOUND",
            format!("设备 {} 不是合法的音频输出目标", output.id),
        ));
    }
    if input.flow == EndpointFlow::Loopback && input.id == output.id {
        return Err(WireErr::new(
            "ROUTE_SELF_LOOP",
            "输入是输出目标自身的环回，必然 100% 数字自激；请改用其他总线或采集源",
        ));
    }
    Ok(())
}

impl Daemon {
    pub(super) fn fail_route(&self, code: &str, message: String) -> WireErr {
        self.set_fault(code, message.clone());
        // A rejected route is an explicit stop, never a silent fallback.
        self.state.store(STATE_STOPPED, Ordering::Relaxed);
        WireErr::new(code, message)
    }

    /// Restore the last successful route from `%LOCALAPPDATA%`. A missing or
    /// unreadable file simply leaves the engine stopped with no preselection.
    pub(super) fn load_persisted_routing(&self) {
        let Some(path) = routing_path() else {
            return;
        };
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let Ok(saved) = serde_json::from_str::<WireRouting>(&text) else {
            return;
        };
        self.set_routing(saved.input_id, saved.output_id, saved.monitor_id);
    }

    pub(super) fn persist_routing(&self) {
        let (input_id, output_id, monitor_id) = self.routing();
        let Some(path) = routing_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let saved = WireRouting {
            input_id,
            output_id,
            monitor_id,
        };
        if let Ok(json) = serde_json::to_string_pretty(&saved) {
            if let Err(error) = std::fs::write(&path, json) {
                eprintln!("vc-engine: 保存音频路由失败：{error}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::WireRunState;

    fn endpoint(id: &str, flow: EndpointFlow, name: &str) -> AudioEndpointInfo {
        AudioEndpointInfo {
            id: id.to_string(),
            name: name.to_string(),
            flow,
            is_default: false,
            sample_rate: 48_000,
            channels: 2,
        }
    }

    #[test]
    fn same_id_loopback_self_feed_is_rejected() {
        let input = endpoint("wasapi:b1", EndpointFlow::Loopback, "Voicemeeter Out B1");
        let output = endpoint("wasapi:b1", EndpointFlow::Render, "Voicemeeter Out B1");
        let error = validate_route(&input, &output).expect_err("self loop must fail");
        assert_eq!(error.code, "ROUTE_SELF_LOOP");
    }

    #[test]
    fn cross_bus_loopback_to_aux_input_is_allowed() {
        let input = endpoint("wasapi:b1", EndpointFlow::Loopback, "Voicemeeter Out B1");
        let output = endpoint("wasapi:aux", EndpointFlow::Render, "Voicemeeter AUX Input");
        assert!(validate_route(&input, &output).is_ok());
    }

    #[test]
    fn physical_capture_to_any_render_is_allowed() {
        let input = endpoint("wasapi:mic", EndpointFlow::Capture, "USB Audio CODEC");
        let output = endpoint("wasapi:aux", EndpointFlow::Render, "Voicemeeter AUX Input");
        assert!(validate_route(&input, &output).is_ok());
    }

    #[test]
    fn missing_device_is_a_hard_error_and_stays_stopped() {
        let daemon = Daemon::new(Vec::new());
        let error = daemon
            .start_runtime("missing-input", "missing-output", None)
            .expect_err("missing device must fail");
        assert_eq!(error.code, "INPUT_NOT_FOUND");
        assert_eq!(daemon.snapshot().run_state, WireRunState::Stopped);
    }
}
