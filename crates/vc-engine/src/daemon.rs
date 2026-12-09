//! `vc-engine daemon`: real audio session, shared state, and command handling
//! for the Tauri control shell.
//!
//! Audio never leaves this process. The pipe only carries a snapshot and
//! measured telemetry; every number surfaced to the UI is read from the
//! streams, the DSP loop, or the process CPU counters.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use vc_audio_io::{AudioEndpointInfo, EndpointFlow};
use vc_protocol::dsp::DspConfig;

use crate::dsp_cell::DspConfigCell;
use crate::runtime::{AiConfig, Runtime};
use crate::wire::{WireDspConfig, WireErr, WireEvent, WireInferenceConfig, WireOk, WireRequest};

#[path = "daemon_route.rs"]
mod daemon_route;
#[path = "daemon_run.rs"]
mod daemon_run;
#[path = "daemon_view.rs"]
mod daemon_view;
pub use daemon_run::run;

const STATE_STOPPED: u8 = 0;
const STATE_STARTING: u8 = 1;
const STATE_RUNNING: u8 = 2;
const STATE_RECOVERING: u8 = 3;
const STATE_FAULTED: u8 = 4;

const STALL_TIMEOUT: Duration = Duration::from_secs(2);
const CPU_SAMPLE_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Debug, Clone)]
pub struct Fault {
    pub code: String,
    pub message: String,
}

struct Routing {
    input_id: Option<String>,
    output_id: Option<String>,
    monitor_id: Option<String>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Optional Alpha neural runtime. Paths are local, gitignored assets; when the
/// variables are absent the engine stays in pure-DSP mode.
fn ai_config_from_env() -> Option<AiConfig> {
    let dir = PathBuf::from(std::env::var_os("VOX_MEANVC2_DIR")?);
    let speaker = PathBuf::from(std::env::var_os("VOX_MEANVC2_SPEAKER")?);
    let model = std::env::var("VOX_MEANVC2_MODEL").unwrap_or_else(|_| "40ms".to_string());
    let chunk_ms = if model == "120ms" { 120 } else { 40 };
    let threads = std::env::var("VOX_MEANVC2_THREADS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(2);
    Some(AiConfig {
        dir,
        speaker,
        model,
        chunk_ms,
        max_threads: threads.clamp(1, 2),
        pin_efficiency_cores: false,
    })
}

pub struct Daemon {
    endpoints: Mutex<Vec<AudioEndpointInfo>>,
    dsp: Arc<DspConfigCell>,
    inference: Mutex<WireInferenceConfig>,
    ai: Option<AiConfig>,
    active_voice: Mutex<Option<String>>,
    bypass: Arc<AtomicBool>,
    runtime: Mutex<Option<Runtime>>,
    routing: Mutex<Routing>,
    fault: Mutex<Option<Fault>>,
    state: AtomicU8,
    cpu_bits: Arc<AtomicU32>,
    shutdown: Arc<AtomicBool>,
    last_frame_count: AtomicU64,
    last_frame_at: Mutex<Instant>,
}

impl Daemon {
    pub fn new(endpoints: Vec<AudioEndpointInfo>) -> Arc<Self> {
        let ai = ai_config_from_env();
        let inference = match ai.as_ref() {
            Some(config) => WireInferenceConfig {
                model: crate::wire::WireModelKind::MeanVc2,
                backend: crate::wire::WireBackend::CpuOnly,
                max_threads: config.max_threads,
                pin_efficiency_cores: config.pin_efficiency_cores,
                chunk_ms: config.chunk_ms,
            },
            None => WireInferenceConfig {
                model: crate::wire::WireModelKind::Bypass,
                backend: crate::wire::WireBackend::CpuOnly,
                max_threads: 1,
                pin_efficiency_cores: false,
                chunk_ms: 40,
            },
        };
        let active_voice = ai.as_ref().map(|_| "builtin-meanvc2".to_string());
        Arc::new(Self {
            endpoints: Mutex::new(endpoints),
            dsp: Arc::new(DspConfigCell::new(DspConfig::default())),
            inference: Mutex::new(inference),
            ai,
            active_voice: Mutex::new(active_voice),
            bypass: Arc::new(AtomicBool::new(false)),
            runtime: Mutex::new(None),
            routing: Mutex::new(Routing {
                input_id: None,
                output_id: None,
                monitor_id: None,
            }),
            fault: Mutex::new(None),
            state: AtomicU8::new(STATE_STOPPED),
            cpu_bits: Arc::new(AtomicU32::new(0.0f32.to_bits())),
            shutdown: Arc::new(AtomicBool::new(false)),
            last_frame_count: AtomicU64::new(0),
            last_frame_at: Mutex::new(Instant::now()),
        })
    }

    pub fn shutdown_requested(&self) -> bool {
        self.shutdown.load(Ordering::Relaxed)
    }

    pub fn devices(&self) -> Vec<AudioEndpointInfo> {
        lock(&self.endpoints).clone()
    }

    fn set_fault(&self, code: impl Into<String>, message: impl Into<String>) {
        *lock(&self.fault) = Some(Fault {
            code: code.into(),
            message: message.into(),
        });
        self.state.store(STATE_FAULTED, Ordering::Relaxed);
    }

    fn clear_fault(&self) {
        *lock(&self.fault) = None;
    }

    pub fn fault(&self) -> Option<Fault> {
        lock(&self.fault).clone()
    }

    pub fn cpu_pct(&self) -> f32 {
        f32::from_bits(self.cpu_bits.load(Ordering::Relaxed))
    }

    fn set_routing(&self, input: Option<String>, output: Option<String>, monitor: Option<String>) {
        let mut routing = lock(&self.routing);
        routing.input_id = input;
        routing.output_id = output;
        routing.monitor_id = monitor;
    }

    fn routing(&self) -> (Option<String>, Option<String>, Option<String>) {
        let routing = lock(&self.routing);
        (
            routing.input_id.clone(),
            routing.output_id.clone(),
            routing.monitor_id.clone(),
        )
    }

    fn stop_runtime(&self) {
        let runtime = lock(&self.runtime).take();
        if let Some(runtime) = runtime {
            runtime.stop();
        }
    }

    fn restart_runtime(&self) {
        if self.state.load(Ordering::Relaxed) != STATE_RUNNING {
            return;
        }
        let (input, output, monitor) = self.routing();
        if let (Some(input), Some(output)) = (input, output) {
            if let Err(error) = self.start_runtime(&input, &output, monitor.as_deref()) {
                self.set_fault(error.code, error.message);
            }
        }
    }

    pub fn start_runtime(
        &self,
        input_id: &str,
        output_id: &str,
        monitor_id: Option<&str>,
    ) -> Result<(), WireErr> {
        self.stop_runtime();
        self.state.store(STATE_STARTING, Ordering::Relaxed);
        // Record the explicit selection immediately so a rejected start still
        // shows the user what was attempted instead of a mysterious blank.
        self.set_routing(
            Some(input_id.to_string()),
            Some(output_id.to_string()),
            monitor_id.map(str::to_string),
        );

        let endpoints = self.devices();
        let input = endpoints
            .iter()
            .find(|endpoint| {
                endpoint.id == input_id
                    && matches!(
                        endpoint.flow,
                        EndpointFlow::Capture | EndpointFlow::Loopback
                    )
            })
            .cloned()
            .ok_or_else(|| {
                self.fail_route("INPUT_NOT_FOUND", format!("找不到音频输入源 {input_id}"))
            })?;
        let output = endpoints
            .iter()
            .find(|endpoint| endpoint.id == output_id && endpoint.flow == EndpointFlow::Render)
            .cloned()
            .ok_or_else(|| {
                self.fail_route(
                    "OUTPUT_NOT_FOUND",
                    format!("找不到音频输出目标 {output_id}"),
                )
            })?;
        let monitor = match monitor_id {
            Some(id) => Some(
                endpoints
                    .iter()
                    .find(|endpoint| endpoint.id == id && endpoint.flow == EndpointFlow::Render)
                    .cloned()
                    .ok_or_else(|| {
                        self.fail_route("MONITOR_NOT_FOUND", format!("找不到耳返设备 {id}"))
                    })?,
            ),
            None => None,
        };

        if let Err(error) = daemon_route::validate_route(&input, &output) {
            self.set_fault(error.code.clone(), error.message.clone());
            self.state.store(STATE_STOPPED, Ordering::Relaxed);
            return Err(error);
        }
        let ai = if lock(&self.inference).model == crate::wire::WireModelKind::MeanVc2 {
            self.ai.clone()
        } else {
            None
        };
        match Runtime::start(
            input.clone(),
            output.clone(),
            monitor.clone(),
            Arc::clone(&self.dsp),
            Arc::clone(&self.bypass),
            ai,
        ) {
            Ok(runtime) => {
                self.set_routing(
                    Some(input.id.clone()),
                    Some(output.id.clone()),
                    monitor.map(|endpoint| endpoint.id),
                );
                *lock(&self.runtime) = Some(runtime);
                self.last_frame_count.store(0, Ordering::Relaxed);
                *lock(&self.last_frame_at) = Instant::now();
                self.clear_fault();
                self.state.store(STATE_RUNNING, Ordering::Relaxed);
                self.persist_routing();
                Ok(())
            }
            Err(message) => {
                // An offline or busy device is a hard error: the engine stays
                // stopped and never substitutes a different endpoint.
                Err(self.fail_route("AUDIO_OPEN_FAILED", message))
            }
        }
    }

    pub fn refresh_devices(&self) -> Result<(), WireErr> {
        match vc_audio_io::device::enumerate_active() {
            Ok(endpoints) => {
                *lock(&self.endpoints) = endpoints;
                Ok(())
            }
            Err(error) => {
                let message = format!("枚举音频设备失败：{error}");
                self.set_fault("DEVICE_ENUM_FAILED", message.clone());
                Err(WireErr::new("DEVICE_ENUM_FAILED", message))
            }
        }
    }

    pub fn telemetry_event(&self) -> Option<WireEvent> {
        let runtime = lock(&self.runtime);
        let runtime = runtime.as_ref()?;
        Some(WireEvent::TelemetryTick {
            input_rms: runtime.telemetry.input_rms(),
            output_rms: runtime.telemetry.output_rms(),
            vad_state: runtime.telemetry.vad_state(),
            ai_sleeping: runtime.telemetry.ai_sleeping(),
            cpu_pct: self.cpu_pct(),
            infer_ms: 0.0,
            latency_ms: runtime.latency_ms,
        })
    }

    /// Catches a stream that silently stopped delivering callbacks.
    pub fn check_stall(&self) -> Option<WireEvent> {
        if self.state.load(Ordering::Relaxed) != STATE_RUNNING {
            return None;
        }
        let frames = {
            let runtime = lock(&self.runtime);
            runtime.as_ref().map(|runtime| runtime.telemetry.frames())?
        };
        if frames != self.last_frame_count.load(Ordering::Relaxed) {
            self.last_frame_count.store(frames, Ordering::Relaxed);
            *lock(&self.last_frame_at) = Instant::now();
            return None;
        }
        if lock(&self.last_frame_at).elapsed() < STALL_TIMEOUT {
            return None;
        }
        self.stop_runtime();
        let message = "音频流超过 2 秒没有回调，设备可能已断开".to_string();
        self.set_fault("AUDIO_STALLED", message.clone());
        Some(WireEvent::EngineFault {
            code: "AUDIO_STALLED".to_string(),
            message,
        })
    }

    pub fn set_bypass(&self, enabled: bool) {
        self.bypass.store(enabled, Ordering::Relaxed);
    }

    pub fn update_dsp(&self, config: WireDspConfig) {
        self.dsp.store(daemon_view::dsp_from_wire(config));
    }

    pub fn request_shutdown(&self) {
        self.shutdown.store(true, Ordering::Relaxed);
        self.stop_runtime();
        self.state.store(STATE_STOPPED, Ordering::Relaxed);
    }

    /// Handles one control request. Returns either a snapshot or a structured error.
    pub fn handle(&self, request: WireRequest) -> Result<WireOk, WireErr> {
        match request {
            WireRequest::GetSnapshot => Ok(WireOk::new(self.snapshot())),
            WireRequest::GetTelemetry => {
                let _ = self.check_stall();
                let telemetry = match self.fault() {
                    Some(fault) => Some(WireEvent::EngineFault {
                        code: fault.code,
                        message: fault.message,
                    }),
                    None => self.telemetry_event(),
                };
                Ok(WireOk::with_telemetry(self.snapshot(), telemetry))
            }
            WireRequest::ListDevices => {
                self.refresh_devices()?;
                Ok(WireOk::new(self.snapshot()))
            }
            WireRequest::SelectEndpoints {
                input_id,
                output_id,
                monitor_id,
            } => {
                let input = input_id.ok_or_else(|| {
                    self.fail_route(
                        "INPUT_NOT_FOUND",
                        "SelectEndpoints 缺少 input_id".to_string(),
                    )
                })?;
                let output = output_id.ok_or_else(|| {
                    self.fail_route(
                        "OUTPUT_NOT_FOUND",
                        "SelectEndpoints 缺少 output_id".to_string(),
                    )
                })?;
                self.start_runtime(&input, &output, monitor_id.as_deref())?;
                Ok(WireOk::new(self.snapshot()))
            }
            WireRequest::UpdateDspConfig { config } => {
                self.update_dsp(config);
                if self.ai.is_some() {
                    self.restart_runtime();
                }
                Ok(WireOk::new(self.snapshot()))
            }
            WireRequest::UpdateInferenceConfig { config } => {
                if config.model != crate::wire::WireModelKind::Bypass && self.ai.is_none() {
                    return Err(WireErr::new(
                        "MODEL_NOT_LOADED",
                        "当前进程没有配置 MeanVC 2 模型目录与音色嵌入，只支持纯 DSP 模式",
                    ));
                }
                *lock(&self.inference) = config;
                self.restart_runtime();
                Ok(WireOk::new(self.snapshot()))
            }
            WireRequest::SelectVoice { voice_id } => {
                if voice_id == "builtin-meanvc2" && self.ai.is_some() {
                    *lock(&self.active_voice) = Some(voice_id);
                    Ok(WireOk::new(self.snapshot()))
                } else {
                    Err(WireErr::new(
                        "VOICE_NOT_LOADED",
                        format!("音色 {voice_id} 未加载：音色资产管线尚未接入"),
                    ))
                }
            }
            WireRequest::SetBypass { enabled } => {
                self.set_bypass(enabled);
                if self.ai.is_some() {
                    self.restart_runtime();
                }
                Ok(WireOk::new(self.snapshot()))
            }
            WireRequest::SetHotkeys { .. } => Err(WireErr::new(
                "HOTKEYS_NOT_IMPLEMENTED",
                "全局热键注册尚未接入引擎守护进程",
            )),
            WireRequest::ShutdownEngine => {
                self.request_shutdown();
                Ok(WireOk::new(self.snapshot()))
            }
            WireRequest::ImportVoice { .. } => Err(WireErr::new(
                "VOICE_IMPORT_NOT_IMPLEMENTED",
                "参考音频特征提取尚未接入（Wave 2-C）",
            )),
            WireRequest::RenameVoice { .. } => {
                Err(WireErr::new("VOICE_NOT_LOADED", "没有可重命名的已加载音色"))
            }
            WireRequest::DeleteVoice { .. } => {
                Err(WireErr::new("VOICE_NOT_LOADED", "没有可删除的已加载音色"))
            }
            WireRequest::UpdateVoiceTuning { .. } => {
                Err(WireErr::new("VOICE_NOT_LOADED", "没有可调音的已加载音色"))
            }
        }
    }
}
