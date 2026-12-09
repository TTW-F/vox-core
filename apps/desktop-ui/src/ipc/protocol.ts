/**
 * Control-plane wire types for `\\.\pipe\vox-core-engine-v1`.
 *
 * Field names and enum spellings mirror docs/CONTRACTS.md §3 one-to-one so the
 * Rust engine can (de)serialise them with serde defaults. Frames are
 * length-prefixed UTF-8 JSON; the Tauri host owns the pipe, this module only
 * describes payloads.
 *
 * The four `Voice*` requests at the bottom are UI-side extensions that are NOT
 * yet in the frozen command set — they are required by docs/UI_DESIGN.md §3.2
 * (import reference audio, rename, delete, pitch trim) and must be ratified in
 * the Wave 2 `W2-00` contract freeze.
 */

export type VadState = 'Silence' | 'Speech' | 'Hangover';
export type EndpointFlow = 'Capture' | 'Render' | 'Loopback';
export type ModelKind = 'Bypass' | 'MeanVc2' | 'Llvc';
export type InferenceBackend = 'CpuOnly' | 'GpuPreferred' | 'AutoIgpu';
export type EngineRunState = 'Stopped' | 'Starting' | 'Running' | 'Recovering' | 'Faulted';

export interface AudioEndpoint {
  id: string;
  name: string;
  flow: EndpointFlow;
  is_default: boolean;
  sample_rate: number;
  channels: number;
}

export interface DspConfig {
  input_gain_db: number;
  output_gain_db: number;
  denoise_enabled: boolean;
  walkie_talkie_enabled: boolean;
  vad_enabled: boolean;
  vad_prob_threshold: number;
  vad_hangover_ms: number;
  preroll_ms: number;
}

export interface InferenceConfig {
  model: ModelKind;
  backend: InferenceBackend;
  max_threads: number;
  pin_efficiency_cores: boolean;
  chunk_ms: number;
}

/** Mirrors the voice asset manifest (docs/CONTRACTS.md §4) plus UI metadata. */
export interface VoiceAsset {
  schema_version: number;
  voice_id: string;
  display_name: string;
  model_kind: ModelKind;
  embedding_dim: number;
  default_pitch_shift_semitones: number;
  hotkey: string | null;
  built_in: boolean;
  reference_seconds: number | null;
}

export type HotkeyAction = 'ToggleBypass' | 'NextVoice' | 'ToggleWalkieTalkie' | 'SelectVoice';

export interface HotkeyBinding {
  action: HotkeyAction;
  accelerator: string;
  /** Non-null only for `SelectVoice`. */
  voice_id: string | null;
}

export interface EndpointRouting {
  input_id: string | null;
  output_id: string | null;
  monitor_id: string | null;
}

export interface HardwareIsolation {
  cpu_only: boolean;
  efficiency_cores_pinned: boolean;
  dgpu_pct: number;
  dgpu_vram_mb: number;
}

export interface EngineCapabilities {
  /** Real WASAPI capture → DSP → render path is live. */
  dsp_passthrough: boolean;
  /** Optional earback render stream can be opened. */
  monitor: boolean;
  /** Global hotkey registration (RegisterHotKey) is wired. */
  hotkeys: boolean;
  /** Reference-audio import and speaker embedding extraction exist. */
  voice_import: boolean;
  /** A neural voice runtime (MeanVC 2 / LLVC) is loaded. */
  ai_voice: boolean;
}

export interface EngineCounters {
  underruns: number;
  overruns: number;
  frames_processed: number;
  chunks_processed: number;
}

export interface EngineMetrics {
  latency_ms: number;
  p99_infer_ms: number;
  rtf: number;
  cpu_pct: number;
}

export interface EngineSnapshot {
  protocol_version: number;
  run_state: EngineRunState;
  bypass: boolean;
  capabilities: EngineCapabilities;
  endpoints: AudioEndpoint[];
  routing: EndpointRouting;
  dsp: DspConfig;
  inference: InferenceConfig;
  voices: VoiceAsset[];
  active_voice_id: string | null;
  hotkeys: HotkeyBinding[];
  isolation: HardwareIsolation;
  counters: EngineCounters;
  metrics: EngineMetrics;
}

export type ClientRequest =
  | { op: 'GetSnapshot' }
  | { op: 'GetTelemetry' }
  | { op: 'ListDevices' }
  | { op: 'SelectEndpoints'; input_id: string | null; output_id: string | null; monitor_id: string | null }
  | { op: 'UpdateDspConfig'; config: DspConfig }
  | { op: 'UpdateInferenceConfig'; config: InferenceConfig }
  | { op: 'SelectVoice'; voice_id: string }
  | { op: 'SetBypass'; enabled: boolean }
  | { op: 'SetHotkeys'; bindings: HotkeyBinding[] }
  | { op: 'ShutdownEngine' }
  // --- UI extensions pending W2-00 ratification ---------------------------
  | { op: 'ImportVoice'; display_name: string; source_path: string; model_kind: ModelKind }
  | { op: 'RenameVoice'; voice_id: string; display_name: string }
  | { op: 'DeleteVoice'; voice_id: string }
  | { op: 'UpdateVoiceTuning'; voice_id: string; pitch_shift_semitones: number };

export type EngineEvent =
  | {
      type: 'TelemetryTick';
      input_rms: number;
      output_rms: number;
      vad_state: VadState;
      ai_sleeping: boolean;
      cpu_pct: number;
      infer_ms: number;
      latency_ms: number;
    }
  | { type: 'DeviceTopologyChanged' }
  | { type: 'EngineFault'; code: string; message: string };

/** Wire events plus transport-only states owned by the desktop shell. */
export type EngineStreamEvent =
  | EngineEvent
  | { type: 'TransportLost'; message: string }
  | { type: 'TransportRestored' };

export type EngineResponse =
  | { ok: true; snapshot: EngineSnapshot; telemetry?: EngineEvent }
  | { ok: false; code: string; message: string };

export const MODEL_LABELS: Record<ModelKind, string> = {
  MeanVc2: 'MeanVC 2',
  Llvc: 'LLVC',
  Bypass: '原声直通',
};

export const INFERENCE_BACKEND_LABELS: Record<InferenceBackend, string> = {
  CpuOnly: '游戏护航',
  GpuPreferred: '显卡加速',
  AutoIgpu: '自动兼容',
};

export const VAD_LABELS: Record<VadState, string> = {
  Silence: '静音',
  Speech: '说话',
  Hangover: '收尾',
};
