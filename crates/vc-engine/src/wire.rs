//! JSON wire types for the `vox-core-engine-v1` named pipe.
//!
//! Field names and enum spellings mirror `apps/desktop-ui/src/ipc/protocol.ts`
//! and `docs/CONTRACTS.md` §3 one-for-one. These are control-plane DTOs only;
//! the audio hot path never allocates or serialises.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WireVadState {
    Silence,
    Speech,
    Hangover,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WireFlow {
    Capture,
    Render,
    Loopback,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WireRunState {
    Stopped,
    Starting,
    Running,
    Recovering,
    Faulted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WireModelKind {
    Bypass,
    MeanVc2,
    Llvc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WireBackend {
    CpuOnly,
    GpuPreferred,
    AutoIgpu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WireHotkeyAction {
    ToggleBypass,
    NextVoice,
    ToggleWalkieTalkie,
    SelectVoice,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WireEndpoint {
    pub id: String,
    pub name: String,
    pub flow: WireFlow,
    pub is_default: bool,
    pub sample_rate: u32,
    pub channels: u16,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct WireDspConfig {
    pub input_gain_db: f32,
    pub output_gain_db: f32,
    pub denoise_enabled: bool,
    pub walkie_talkie_enabled: bool,
    pub vad_enabled: bool,
    pub vad_prob_threshold: f32,
    pub vad_hangover_ms: u32,
    pub preroll_ms: u32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct WireInferenceConfig {
    pub model: WireModelKind,
    pub backend: WireBackend,
    pub max_threads: usize,
    pub pin_efficiency_cores: bool,
    pub chunk_ms: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WireVoice {
    pub schema_version: u32,
    pub voice_id: String,
    pub display_name: String,
    pub model_kind: WireModelKind,
    pub embedding_dim: usize,
    pub default_pitch_shift_semitones: f32,
    pub hotkey: Option<String>,
    pub built_in: bool,
    pub reference_seconds: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WireHotkey {
    pub action: WireHotkeyAction,
    pub accelerator: String,
    pub voice_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WireRouting {
    pub input_id: Option<String>,
    pub output_id: Option<String>,
    pub monitor_id: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct WireIsolation {
    pub cpu_only: bool,
    pub efficiency_cores_pinned: bool,
    pub dgpu_pct: f32,
    pub dgpu_vram_mb: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct WireCounters {
    pub underruns: u64,
    pub overruns: u64,
    pub frames_processed: u64,
    pub chunks_processed: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct WireMetrics {
    pub latency_ms: f32,
    pub p99_infer_ms: f32,
    pub rtf: f32,
    pub cpu_pct: f32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct WireCapabilities {
    /// Real WASAPI capture → DSP → render path is live.
    pub dsp_passthrough: bool,
    /// Optional earback render stream can be opened.
    pub monitor: bool,
    /// Global hotkey registration (RegisterHotKey) is wired.
    pub hotkeys: bool,
    /// Reference-audio import and speaker embedding extraction exist.
    pub voice_import: bool,
    /// A neural voice runtime (MeanVC 2 / LLVC) is loaded.
    pub ai_voice: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WireSnapshot {
    pub protocol_version: u16,
    pub run_state: WireRunState,
    pub bypass: bool,
    pub capabilities: WireCapabilities,
    pub endpoints: Vec<WireEndpoint>,
    pub routing: WireRouting,
    pub dsp: WireDspConfig,
    pub inference: WireInferenceConfig,
    pub voices: Vec<WireVoice>,
    pub active_voice_id: Option<String>,
    pub hotkeys: Vec<WireHotkey>,
    pub isolation: WireIsolation,
    pub counters: WireCounters,
    pub metrics: WireMetrics,
}

/// Some fields are schema-only today: the daemon parses them to reject or
/// reserve the op, while the audio side does not consume them yet.
#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op")]
pub enum WireRequest {
    GetSnapshot,
    GetTelemetry,
    ListDevices,
    SelectEndpoints {
        input_id: Option<String>,
        output_id: Option<String>,
        monitor_id: Option<String>,
    },
    UpdateDspConfig {
        config: WireDspConfig,
    },
    UpdateInferenceConfig {
        config: WireInferenceConfig,
    },
    SelectVoice {
        voice_id: String,
    },
    SetBypass {
        enabled: bool,
    },
    SetHotkeys {
        bindings: Vec<WireHotkey>,
    },
    ShutdownEngine,
    ImportVoice {
        display_name: String,
        source_path: String,
        model_kind: WireModelKind,
    },
    RenameVoice {
        voice_id: String,
        display_name: String,
    },
    DeleteVoice {
        voice_id: String,
    },
    UpdateVoiceTuning {
        voice_id: String,
        pitch_shift_semitones: f32,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct WireOk {
    pub ok: bool,
    pub snapshot: WireSnapshot,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub telemetry: Option<WireEvent>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WireErr {
    pub ok: bool,
    pub code: String,
    pub message: String,
}

/// Events remain part of the wire contract even when a skeleton build cannot
/// emit one yet (topology changes arrive in W2-A).
#[allow(dead_code)]
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type")]
pub enum WireEvent {
    TelemetryTick {
        input_rms: f32,
        output_rms: f32,
        vad_state: WireVadState,
        ai_sleeping: bool,
        cpu_pct: f32,
        infer_ms: f32,
        latency_ms: f32,
    },
    DeviceTopologyChanged,
    EngineFault {
        code: String,
        message: String,
    },
}

impl WireOk {
    pub fn new(snapshot: WireSnapshot) -> Self {
        Self {
            ok: true,
            snapshot,
            telemetry: None,
        }
    }

    pub fn with_telemetry(snapshot: WireSnapshot, telemetry: Option<WireEvent>) -> Self {
        Self {
            ok: true,
            snapshot,
            telemetry,
        }
    }
}

impl WireErr {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            ok: false,
            code: code.into(),
            message: message.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_ops_match_frontend_spellings() {
        let request: WireRequest = serde_json::from_str(r#"{"op":"GetSnapshot"}"#).unwrap();
        assert!(matches!(request, WireRequest::GetSnapshot));
        let request: WireRequest = serde_json::from_str(r#"{"op":"GetTelemetry"}"#).unwrap();
        assert!(matches!(request, WireRequest::GetTelemetry));
        let request: WireRequest =
            serde_json::from_str(r#"{"op":"SetBypass","enabled":true}"#).unwrap();
        assert!(matches!(request, WireRequest::SetBypass { enabled: true }));
    }

    #[test]
    fn telemetry_event_tags_with_type() {
        let event = WireEvent::TelemetryTick {
            input_rms: 0.1,
            output_rms: 0.2,
            vad_state: WireVadState::Speech,
            ai_sleeping: false,
            cpu_pct: 1.5,
            infer_ms: 0.0,
            latency_ms: 27.5,
        };
        let json = serde_json::to_value(&event).unwrap();
        assert_eq!(json["type"], "TelemetryTick");
        assert_eq!(json["vad_state"], "Speech");
    }

    #[test]
    fn snapshot_serialises_snake_case_fields() {
        let snapshot = WireSnapshot {
            protocol_version: 1,
            run_state: WireRunState::Running,
            bypass: false,
            capabilities: WireCapabilities {
                dsp_passthrough: true,
                monitor: true,
                hotkeys: false,
                voice_import: false,
                ai_voice: false,
            },
            endpoints: Vec::new(),
            routing: WireRouting {
                input_id: None,
                output_id: None,
                monitor_id: None,
            },
            dsp: WireDspConfig {
                input_gain_db: 0.0,
                output_gain_db: 0.0,
                denoise_enabled: true,
                walkie_talkie_enabled: false,
                vad_enabled: true,
                vad_prob_threshold: 0.45,
                vad_hangover_ms: 200,
                preroll_ms: 40,
            },
            inference: WireInferenceConfig {
                model: WireModelKind::Bypass,
                backend: WireBackend::CpuOnly,
                max_threads: 1,
                pin_efficiency_cores: false,
                chunk_ms: 40,
            },
            voices: Vec::new(),
            active_voice_id: None,
            hotkeys: Vec::new(),
            isolation: WireIsolation {
                cpu_only: true,
                efficiency_cores_pinned: false,
                dgpu_pct: 0.0,
                dgpu_vram_mb: 0,
            },
            counters: WireCounters {
                underruns: 0,
                overruns: 0,
                frames_processed: 0,
                chunks_processed: 0,
            },
            metrics: WireMetrics {
                latency_ms: 0.0,
                p99_infer_ms: 0.0,
                rtf: 0.0,
                cpu_pct: 0.0,
            },
        };
        let json = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(json["run_state"], "Running");
        assert!(json.get("active_voice_id").is_some());
    }
}
