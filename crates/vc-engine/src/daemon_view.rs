//! Read-only projections of daemon state into the wire snapshot.
//!
//! Kept separate from the command loop so that no single source file grows
//! past the repository ceiling.

use std::sync::atomic::Ordering;

use vc_audio_io::{AudioEndpointInfo, EndpointFlow};
use vc_protocol::dsp::DspConfig;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::{
    GetActiveProcessorCount, GetCurrentProcess, GetProcessTimes, ALL_PROCESSOR_GROUPS,
};

use super::{lock, Daemon, STATE_FAULTED, STATE_RECOVERING, STATE_RUNNING, STATE_STARTING};
use crate::wire::{
    WireCounters, WireDspConfig, WireEndpoint, WireFlow, WireHotkey, WireIsolation, WireMetrics,
    WireModelKind, WireRouting, WireRunState, WireSnapshot, WireVoice,
};

pub(super) fn state_name(state: u8) -> WireRunState {
    match state {
        STATE_STARTING => WireRunState::Starting,
        STATE_RUNNING => WireRunState::Running,
        STATE_RECOVERING => WireRunState::Recovering,
        STATE_FAULTED => WireRunState::Faulted,
        _ => WireRunState::Stopped,
    }
}

pub(super) fn wire_flow(flow: EndpointFlow) -> WireFlow {
    match flow {
        EndpointFlow::Capture => WireFlow::Capture,
        EndpointFlow::Render => WireFlow::Render,
        EndpointFlow::Loopback => WireFlow::Loopback,
    }
}

pub(super) fn wire_dsp(config: DspConfig) -> WireDspConfig {
    WireDspConfig {
        input_gain_db: config.input_gain_db,
        output_gain_db: config.output_gain_db,
        denoise_enabled: config.denoise_enabled,
        walkie_talkie_enabled: config.walkie_talkie_enabled,
        vad_enabled: config.vad_enabled,
        vad_prob_threshold: config.vad_prob_threshold,
        vad_hangover_ms: config.vad_hangover_ms,
        preroll_ms: config.preroll_ms,
    }
}

pub(super) fn dsp_from_wire(config: WireDspConfig) -> DspConfig {
    DspConfig {
        input_gain_db: config.input_gain_db.clamp(-24.0, 24.0),
        output_gain_db: config.output_gain_db.clamp(-24.0, 24.0),
        denoise_enabled: config.denoise_enabled,
        walkie_talkie_enabled: config.walkie_talkie_enabled,
        vad_enabled: config.vad_enabled,
        vad_prob_threshold: config.vad_prob_threshold.clamp(0.0, 1.0),
        vad_hangover_ms: config.vad_hangover_ms.clamp(0, 2000),
        preroll_ms: config.preroll_ms.clamp(0, 200),
    }
}

fn wire_endpoint(endpoint: &AudioEndpointInfo) -> WireEndpoint {
    WireEndpoint {
        id: endpoint.id.clone(),
        name: endpoint.name.clone(),
        flow: wire_flow(endpoint.flow),
        is_default: endpoint.is_default,
        sample_rate: endpoint.sample_rate,
        channels: endpoint.channels,
    }
}

pub(super) fn process_cpu_100ns() -> u64 {
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    let ok = unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    };
    if ok.is_err() {
        return 0;
    }
    let combine = |low: u32, high: u32| ((high as u64) << 32) | low as u64;
    combine(kernel.dwLowDateTime, kernel.dwHighDateTime)
        + combine(user.dwLowDateTime, user.dwHighDateTime)
}

pub(super) fn logical_processors() -> f64 {
    let count = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) };
    f64::from(count.max(1))
}

impl Daemon {
    pub fn snapshot(&self) -> WireSnapshot {
        let endpoints = self.devices();
        let (input_id, output_id, monitor_id) = self.routing();
        let (counters, latency_ms) = {
            let runtime = lock(&self.runtime);
            match runtime.as_ref() {
                Some(runtime) => (runtime.counters(), runtime.latency_ms),
                None => (
                    WireCounters {
                        underruns: 0,
                        overruns: 0,
                        frames_processed: 0,
                        chunks_processed: 0,
                    },
                    0.0,
                ),
            }
        };

        WireSnapshot {
            protocol_version: 1,
            run_state: state_name(self.state.load(Ordering::Relaxed)),
            bypass: self.bypass.load(Ordering::Relaxed),
            capabilities: crate::wire::WireCapabilities {
                dsp_passthrough: true,
                monitor: true,
                hotkeys: false,
                voice_import: false,
                ai_voice: self.ai.is_some(),
            },
            endpoints: endpoints.iter().map(wire_endpoint).collect(),
            routing: WireRouting {
                input_id,
                output_id,
                monitor_id,
            },
            dsp: wire_dsp(self.dsp.load()),
            inference: *lock(&self.inference),
            voices: if self.ai.is_some() {
                vec![WireVoice {
                    schema_version: 1,
                    voice_id: "builtin-meanvc2".to_string(),
                    display_name: "内置·清澈".to_string(),
                    model_kind: WireModelKind::MeanVc2,
                    embedding_dim: 256,
                    default_pitch_shift_semitones: 0.0,
                    hotkey: None,
                    built_in: true,
                    reference_seconds: None,
                }]
            } else {
                Vec::new()
            },
            active_voice_id: lock(&self.active_voice).clone(),
            hotkeys: Vec::<WireHotkey>::new(),
            isolation: WireIsolation {
                cpu_only: true,
                efficiency_cores_pinned: self
                    .ai
                    .as_ref()
                    .map_or(false, |config| config.pin_efficiency_cores),
                dgpu_pct: 0.0,
                dgpu_vram_mb: 0,
            },
            counters,
            metrics: WireMetrics {
                latency_ms,
                p99_infer_ms: 0.0,
                rtf: 0.0,
                cpu_pct: self.cpu_pct(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inference_preference_survives_snapshot() {
        use crate::daemon::Daemon;
        use crate::wire::{WireBackend, WireInferenceConfig, WireModelKind, WireRequest};

        let daemon = Daemon::new(Vec::new());
        let config = WireInferenceConfig {
            model: WireModelKind::Bypass,
            backend: WireBackend::GpuPreferred,
            max_threads: 2,
            pin_efficiency_cores: false,
            chunk_ms: 120,
        };
        assert!(daemon
            .handle(WireRequest::UpdateInferenceConfig { config })
            .is_ok());
        assert_eq!(
            daemon.snapshot().inference.backend,
            WireBackend::GpuPreferred
        );
    }

    #[test]
    fn state_names_cover_every_value() {
        assert_eq!(state_name(STATE_RUNNING), WireRunState::Running);
        assert_eq!(state_name(STATE_FAULTED), WireRunState::Faulted);
        assert_eq!(state_name(99), WireRunState::Stopped);
    }

    #[test]
    fn dsp_wire_clamps_untrusted_values() {
        let wire = WireDspConfig {
            input_gain_db: 100.0,
            output_gain_db: -100.0,
            denoise_enabled: true,
            walkie_talkie_enabled: false,
            vad_enabled: true,
            vad_prob_threshold: 3.0,
            vad_hangover_ms: 9000,
            preroll_ms: 900,
        };
        let config = dsp_from_wire(wire);
        assert_eq!(config.input_gain_db, 24.0);
        assert_eq!(config.output_gain_db, -24.0);
        assert_eq!(config.vad_prob_threshold, 1.0);
        assert_eq!(config.vad_hangover_ms, 2000);
        assert_eq!(config.preroll_ms, 200);
    }
}
