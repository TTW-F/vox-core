# CONTRACTS.md — 跨模块接口、缓冲容量与 IPC 契约规范

- **文档状态**：FROZEN（首席架构师定稿）
- **约束效力**：所有并行泳道（`W1-A/B/C`、`W2-A/B/C`）必须 100% 严格按本文档签名实现或调用，严禁私自增删字段或更改签名。如需变更必须向架构师提交 RFC。

---

## 1. 全局音频与环形缓冲容量常量（`vc-protocol::audio`）

```rust
pub const INTERNAL_SAMPLE_RATE: u32 = 48_000;
pub const DSP_FRAME_SAMPLES: usize = 480;         // 10ms @ 48kHz
pub const INFER_SAMPLE_RATE: u32 = 16_000;
pub const INFER_CHUNK_SAMPLES: usize = 640;       // 40ms @ 16kHz
pub const PREROLL_FRAMES_48K: usize = 4;          // 40ms @ 48kHz (4 * 480)
pub const SOLA_OVERLAP_SAMPLES_16K: usize = 160;  // 10ms @ 16kHz
pub const SOLA_MAX_LAG_SAMPLES_16K: usize = 64;   // 4ms @ 16kHz

// 跨线程无锁环形缓冲区固定容量（初始化一次性预分配）
pub const RB_CAP_TO_DSP_SAMPLES: usize = 4_800;   // 100ms @ 48kHz
pub const RB_DSP_TO_INFER_SAMPLES: usize = 3_200; // 200ms @ 16kHz
pub const RB_INFER_TO_OUT_SAMPLES: usize = 4_800; // 100ms @ 48kHz
pub const RB_MONITOR_SAMPLES: usize = 4_800;      // 100ms @ 48kHz (耳返旁路)
```

---

## 2. `vc-protocol` 冻结数据结构与 Trait（Wave 1 完整版）

### 2.1 `crates/vc-protocol/src/audio.rs`

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndpointFlow {
    Capture,
    Render,
    Loopback,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioEndpointInfo {
    pub id: String,
    pub name: String,
    pub flow: EndpointFlow,
    pub is_default: bool,
    pub sample_rate: u32,
    pub channels: u16,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StreamMetrics {
    pub negotiated_period_ms: f32,
    pub sample_rate: u32,
    pub channels: u16,
    pub overruns: u64,
    pub underruns: u64,
}
```

### 2.2 `crates/vc-protocol/src/dsp.rs`

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VadState {
    Silence,
    Speech,
    Hangover,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DspConfig {
    pub input_gain_db: f32,           // 默认 0.0, 范围 [-24.0, +24.0]
    pub output_gain_db: f32,          // 默认 0.0, 范围 [-24.0, +24.0]
    pub denoise_enabled: bool,        // 默认 true
    pub walkie_talkie_enabled: bool,  // 默认 false
    pub vad_enabled: bool,            // 默认 true
    pub vad_prob_threshold: f32,      // 默认 0.45 (RNNoise 语音概率阈值)
    pub vad_hangover_ms: u32,         // 默认 200
    pub preroll_ms: u32,              // 默认 40
}

impl Default for DspConfig {
    fn default() -> Self {
        Self {
            input_gain_db: 0.0,
            output_gain_db: 0.0,
            denoise_enabled: true,
            walkie_talkie_enabled: false,
            vad_enabled: true,
            vad_prob_threshold: 0.45,
            vad_hangover_ms: 200,
            preroll_ms: 40,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DspTelemetry {
    pub rms_level: f32,
    pub vad_probability: f32,
    pub vad_state: VadState,
    pub ai_sleeping: bool,
    pub frames_processed: u64,
    pub last_frame_us: u64,
}
```

### 2.3 `crates/vc-protocol/src/inference.rs`

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InferenceBackend {
    CpuOnly,   // 默认且强制不触碰独立显卡
    AutoIgpu,  // 仅允许核显/NPU，硬过滤 NVIDIA/AMD dGPU
}

impl Default for InferenceBackend {
    fn default() -> Self {
        Self::CpuOnly
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelKind {
    Bypass,
    MeanVc2,
    Llvc,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InferenceConfig {
    pub model: ModelKind,
    pub backend: InferenceBackend,
    pub max_threads: usize,          // 默认 2
    pub pin_efficiency_cores: bool,  // 默认 true
    pub chunk_ms: u32,               // 默认 40
}

impl Default for InferenceConfig {
    fn default() -> Self {
        Self {
            model: ModelKind::Bypass,
            backend: InferenceBackend::CpuOnly,
            max_threads: 2,
            pin_efficiency_cores: true,
            chunk_ms: 40,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InferenceMetrics {
    pub chunk_ms: f32,
    pub avg_infer_ms: f32,
    pub p99_infer_ms: f32,
    pub rtf: f32,
    pub chunks_processed: u64,
}

/// 所有变声推理引擎必须实现的统一同步流式契约
pub trait VoiceConverter: Send {
    fn chunk_samples(&self) -> usize;
    fn sample_rate(&self) -> u32;
    fn reset_state(&mut self);
    fn set_speaker_embedding(&mut self, embedding: &[f32]) -> Result<(), String>;
    fn process_chunk(&mut self, input: &[f32], output: &mut [f32]) -> Result<(), String>;
}
```

---

## 3. Windows Named Pipe IPC 协议预冻结（Wave 2 生效）

- **管道路径**：`\\.\pipe\vox-core-engine-v1`
- **线缆帧格式**：`[u32 little-endian length (最大 65536 字节)][UTF-8 JSON payload]`
- **连接规则**：单客户端控制模式；UI 最小化退托盘销毁 WebView 后自动断开管道，`vc-engine` 检测到断连后**立即停止 30Hz 电平表推送**，零后台 IPC 消耗。
- **核心指令集（`ClientRequest`）**：
  - `GetSnapshot`：拉取当前设备、DSP、推理配置、已加载音色与运行状态
  - `ListDevices`：重新枚举全部 `DEVICE_STATE_ACTIVE` 端点
  - `SelectEndpoints { input_id, output_id, monitor_id }`
  - `UpdateDspConfig(DspConfig)`
  - `UpdateInferenceConfig(InferenceConfig)`
  - `SelectVoice { voice_id }`（热替换 Speaker Embedding）
  - `SetBypass { enabled: bool }`
  - `SetHotkeys { bindings: Vec<HotkeyBinding> }`
  - `ShutdownEngine`
- **服务端事件（`EngineEvent`，仅在连接存活时推送）**：
  - `TelemetryTick { input_rms, output_rms, vad_state, ai_sleeping, cpu_pct, infer_ms, latency_ms }`（限频 <= 30Hz）
  - `DeviceTopologyChanged`
  - `EngineFault { code, message }`

---

## 4. 音色资产包清单契约（`voices/<voice_id>/manifest.json`，Wave 2 生效）

```json
{
  "schema_version": 1,
  "voice_id": "tactical-female-01",
  "display_name": "清亮女声",
  "model_kind": "MeanVc2",
  "embedding_file": "speaker.f32bin",
  "embedding_dim": 256,
  "default_pitch_shift_semitones": 0.0,
  "hotkey": "Ctrl+Alt+1"
}
```
