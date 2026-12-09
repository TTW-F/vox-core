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

#### 2.2.1 降噪后端内部契约（`vc-dsp`，不进入 `DspConfig`）

`DspConfig` 保持上述字段零变更，`vc-engine` 无需修改。`vc-dsp` 内部通过构造参数选择后端：

```rust
pub enum DenoiseBackend {
    Off,
    #[default]
    DeepFilterNet3, // 默认：官方 v0.5.6，48 kHz / 480 samples，算法时延 30 ms
    RnnoiseV2,      // 显式 fallback：RNNoise 0.2，480 samples，算法时延 20 ms
}

impl DenoiseStage {
    pub fn new() -> Self;                                  // 默认 DeepFilterNet3；失败回退 RnnoiseV2
    pub fn try_new() -> Result<Self, DspError>;
    pub fn with_backend(backend: DenoiseBackend) -> Result<Self, DspError>;
    pub fn process(
        &mut self,
        frame: &[f32; 480],
        output: &mut [f32; 480],
    ) -> f32;                                             // 现有双参数签名不变
}
```

- `process` 输入/输出严格保持归一化 `[-1.0, 1.0]`；RNNoise fallback 内部与 i16 scale 精确往返。
- `Off` 为零延迟直通；`DeepFilterNet3` 初始化失败（缺权重 / SHA-256 不符 / tract 初始化失败）必须记录告警并自动回退 `RnnoiseV2`，严禁 panic；若 fallback 也不可用，返回 `DspError::DenoiseInit`。
- DFN3 的 `process` 返回官方模型输出的局部 SNR，归一化为 `[0.0, 1.0]` 后喂给现有 `VadGate`（线性映射 `((lsnr + 15.0)/50.0).clamp(0,1)`，阈值 0.45 约对应 7.5 dB）；不引入 Silero / WebRTC 等新 VAD 模型。模型不可用时沿用能量判据支撑 200 ms 闭麦休眠。
- 模型权重不纳入 Git：DFN3 为 gitignored `models/weights/deepfilternet3/DeepFilterNet3_onnx.tar.gz`（7,983,136 B，SHA-256 `C94D91F7...B63616`），由 `scripts/fetch_dfn3_model.ps1` 下载并校验；RNNoise fallback 为 gitignored `models/weights/rnnoise2/rnnoise_data.c`，由 `scripts/fetch_rnnoise2_model.ps1` 下载并校验。DFN3 依赖固定官方 git tag `v0.5.6`（commit `978576aa`），不启用 `default-model` include_bytes 路径，源码/FFI 与 C 引擎声明入库。

### 2.3 `crates/vc-protocol/src/inference.rs`

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InferenceBackend {
    CpuOnly,      // 默认：纯 CPU 护航，不初始化任何 GPU Provider
    GpuPreferred, // 可选：优先 DirectML（核显/独显统一），不可用或初始化失败时静默回退 CPU
    AutoIgpu,     // 兼容别名：行为等价于 GpuPreferred，保留以免破坏既有调用方
}

impl InferenceBackend {
    /// 将历史别名 `AutoIgpu` 归一为 `GpuPreferred`。
    pub const fn canonical(self) -> Self;
    /// 调用方是否显式请求了 GPU 加速（`AutoIgpu` 同样视为请求）。
    pub const fn is_gpu_preferred(self) -> bool;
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

#### 2.3.1 推理后端挡位语义（W2-00-UNBLOCK-GPU）

- `InferenceConfig::default()` 的 `backend` 必须继续为 `CpuOnly`；默认挡不注册任何 DirectML / CUDA Execution Provider，独显维持 ~0% / 0 MB。
- `GpuPreferred` 只允许通过 **DirectML** 调用可用核显或独显，不引入 CUDA / cuDNN / TensorRT 依赖。无可用适配器、驱动不兼容或 EP 初始化失败时，必须记录告警并静默回退 `CpuOnly`，严禁 panic。
- `AutoIgpu` 是 `GpuPreferred` 的兼容别名：`canonical()` 返回 `GpuPreferred`，旧线缆值不需要迁移；若旧客户端发送 `AutoIgpu`，引擎不得以非法枚举拒绝。
- 后端挡位在引擎启动、构造推理引擎时一次性选定，不支持运行期热切换或适配器动态漂移；切换挡位必须由用户显式操作并重启引擎，避免音频断流与显存尖峰。
- 具体 DirectML EP 接线落地前，`GpuPreferred` 请求必须按 `CpuOnly` 执行，并在能力位 / 遥测中如实上报实际生效挡位，不得虚报 GPU 已启用。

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

## 5. 音频路由纪律（W2-P0-CPAL-CLEAN 冻结）

1. **端点 ID**：统一使用 `cpal::DeviceId` 的字符串形式，WASAPI 下形如 `wasapi:{0.0.1.00000000}.{guid}`；持久化与 `SelectEndpoints` 均以此为准，禁止再用裸 GUID 或名称做唯一键。
2. **合法输入源**：`flow == Capture`（物理/虚拟采集）或 `flow == Loopback`（任意 Render 端点的环回视图）。**合法输出目标 / 耳返**：`flow == Render`。
3. **放行规则**：任意 `Capture | Loopback → Render` 组合一律放行，包括 Voicemeeter / Sonar / VB-Cable 各总线之间的串联跳线。严禁任何“同族设备/虚拟声卡”启发式硬拦截。
4. **唯一硬拒绝**：`input.flow == Loopback && input.id == output.id`，返回 `ROUTE_SELF_LOOP`；其余组合不得以“可能成环/串音”为由拒绝启动。输出等于系统默认播放设备时仅记录可忽略警告。
5. **启动与持久化**：引擎冷启动固定 `Stopped`；`SelectEndpoints` 是唯一显式启动入口。指定 ID 不存在或打开失败必须返回 `INPUT_NOT_FOUND` / `OUTPUT_NOT_FOUND` / `AUDIO_OPEN_FAILED` 并停留 `Stopped`，严禁回退默认端点或自动拉流。成功路由写入 `%LOCALAPPDATA%\vox-core\routing.json`，下次启动只恢复选择、不自动运行。
6. **文案**：文档、日志与 UI 统一使用「音频输入源」/「音频输出目标」/「本地耳返」，列表标注 `[采集]` / `[环回]` / `[播放]`。