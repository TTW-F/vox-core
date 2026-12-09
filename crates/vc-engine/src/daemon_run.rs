//! Process bootstrap for `vc-engine daemon`: strict device selection, CPU
//! sampler, optional two-second self test, then the named-pipe service loop.

use std::process::ExitCode;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use vc_audio_io::{AudioEndpointInfo, EndpointFlow};

use super::daemon_view::{logical_processors, process_cpu_100ns};
use super::{AiConfig, Daemon, CPU_SAMPLE_INTERVAL};
use crate::pipe;
use crate::wire::WireRunState;

fn spawn_cpu_monitor(daemon: &Arc<Daemon>) {
    let cpu_bits = Arc::clone(&daemon.cpu_bits);
    let shutdown = Arc::clone(&daemon.shutdown);
    let cores = logical_processors();
    let spawned = thread::Builder::new()
        .name("vox-engine-cpu".to_string())
        .spawn(move || {
            let mut last_cpu = process_cpu_100ns();
            let mut last_at = Instant::now();
            while !shutdown.load(Ordering::Relaxed) {
                thread::sleep(CPU_SAMPLE_INTERVAL);
                let cpu = process_cpu_100ns();
                let elapsed = last_at.elapsed().as_secs_f64();
                if elapsed > 0.0 && cpu >= last_cpu {
                    let delta = (cpu - last_cpu) as f64;
                    let pct = (delta / (elapsed * 10_000_000.0) / cores * 100.0) as f32;
                    cpu_bits.store(pct.clamp(0.0, 100.0).to_bits(), Ordering::Relaxed);
                }
                last_cpu = cpu;
                last_at = Instant::now();
            }
        });
    if let Err(error) = spawned {
        eprintln!("vc-engine: CPU 采样线程启动失败：{error}");
    }
}

fn parse_flag(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|arg| arg == flag)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

fn ai_from_flags(args: &[String]) -> Option<AiConfig> {
    let dir = parse_flag(args, "--meanvc2-dir")?;
    let speaker = parse_flag(args, "--meanvc2-speaker")?;
    let model = parse_flag(args, "--meanvc2-model").unwrap_or_else(|| "40ms".to_string());
    Some(AiConfig {
        dir: dir.into(),
        speaker: speaker.into(),
        chunk_ms: if model == "120ms" { 120 } else { 40 },
        model,
        max_threads: 2,
        pin_efficiency_cores: false,
    })
}

fn accepts_flow(actual: EndpointFlow, wanted: EndpointFlow) -> bool {
    match wanted {
        EndpointFlow::Capture => matches!(actual, EndpointFlow::Capture | EndpointFlow::Loopback),
        EndpointFlow::Loopback => actual == EndpointFlow::Loopback,
        EndpointFlow::Render => actual == EndpointFlow::Render,
    }
}

/// Resolve exactly the endpoint the user named. There is deliberately no
/// default-device fallback: an offline device must surface as an error.
fn select_device(
    endpoints: &[AudioEndpointInfo],
    flow: EndpointFlow,
    want: &str,
) -> Result<AudioEndpointInfo, String> {
    let trimmed = want.trim();
    if trimmed.is_empty() {
        return Err("未指定设备名称或 ID".to_string());
    }
    if let Some(exact) = endpoints
        .iter()
        .find(|endpoint| accepts_flow(endpoint.flow, flow) && endpoint.id == trimmed)
    {
        return Ok(exact.clone());
    }

    let matches: Vec<_> = endpoints
        .iter()
        .filter(|endpoint| {
            accepts_flow(endpoint.flow, flow)
                && vc_audio_io::device::name_matches(&endpoint.name, trimmed)
        })
        .collect();
    if flow == EndpointFlow::Capture {
        if let Some(capture) = matches
            .iter()
            .find(|endpoint| endpoint.flow == EndpointFlow::Capture)
        {
            return Ok((*capture).clone());
        }
    }
    matches
        .first()
        .map(|endpoint| (*endpoint).clone())
        .ok_or_else(|| format!("找不到匹配「{trimmed}」的音频设备"))
}

pub fn run(args: &[String]) -> ExitCode {
    let selftest = args.iter().any(|arg| arg == "--selftest");
    let no_ai = args.iter().any(|arg| arg == "--no-ai");
    let input_want = parse_flag(args, "--input");
    let output_want = parse_flag(args, "--output");
    let monitor_want = parse_flag(args, "--monitor");

    let endpoints = match vc_audio_io::device::enumerate_active() {
        Ok(endpoints) => endpoints,
        Err(error) => {
            eprintln!("vc-engine: 无法枚举音频设备：{error}");
            Vec::new()
        }
    };

    let daemon = if no_ai {
        Daemon::new_with_ai(endpoints.clone(), None)
    } else if let Some(ai) = ai_from_flags(args) {
        Daemon::new_with_ai(endpoints.clone(), Some(ai))
    } else {
        Daemon::new(endpoints.clone())
    };
    daemon.load_persisted_routing();
    spawn_cpu_monitor(&daemon);
    if endpoints.is_empty() {
        daemon.set_fault("NO_AUDIO_DEVICES", "系统中没有可用的音频端点");
    }

    match (input_want.as_deref(), output_want.as_deref()) {
        (Some(input_want), Some(output_want)) => {
            let route =
                select_device(&endpoints, EndpointFlow::Capture, input_want).and_then(|input| {
                    select_device(&endpoints, EndpointFlow::Render, output_want)
                        .map(|output| (input, output))
                });
            match route {
                Ok((input, output)) => {
                    let monitor = monitor_want.as_deref().and_then(|want| {
                        select_device(&endpoints, EndpointFlow::Render, want).ok()
                    });
                    let monitor_id = monitor.as_ref().map(|endpoint| endpoint.id.clone());
                    match daemon.start_runtime(&input.id, &output.id, monitor_id.as_deref()) {
                        Ok(()) => eprintln!(
                            "vc-engine: 音频输入源「{}」→ 输出目标「{}」{}{}",
                            input.name,
                            output.name,
                            monitor
                                .as_ref()
                                .map(|endpoint| format!("，耳返「{}」", endpoint.name))
                                .unwrap_or_default(),
                            if daemon.bypass.load(Ordering::Relaxed) {
                                "（直通）"
                            } else {
                                ""
                            }
                        ),
                        Err(error) => {
                            eprintln!("vc-engine: 启动音频流失败：{}", error.message)
                        }
                    }
                }
                Err(message) => eprintln!("vc-engine: 设备解析失败：{message}；保持 Stopped"),
            }
        }
        (None, None) => {
            eprintln!("vc-engine: 引擎冷启动保持 Stopped，等待控制面显式选择音频输入源与输出目标");
        }
        _ => {
            eprintln!("vc-engine: --input 与 --output 必须同时提供；当前保持 Stopped");
        }
    }

    if selftest {
        thread::sleep(Duration::from_secs(2));
        let snapshot = daemon.snapshot();
        let telemetry = daemon.telemetry_event();
        match serde_json::to_string_pretty(&snapshot) {
            Ok(json) => println!("{json}"),
            Err(error) => eprintln!("vc-engine: 快照序列化失败：{error}"),
        }
        if let Some(event) = telemetry {
            if let Ok(json) = serde_json::to_string(&event) {
                println!("{json}");
            }
        }
        let healthy = snapshot.run_state == WireRunState::Running
            || (snapshot.run_state == WireRunState::Stopped && daemon.fault().is_none());
        daemon.request_shutdown();
        return if healthy {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }

    let serve_result = pipe::serve(Arc::clone(&daemon));
    daemon.request_shutdown();
    if let Err(error) = serve_result {
        eprintln!("vc-engine: 命名管道服务失败：{error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint(id: &str, flow: EndpointFlow, name: &str, is_default: bool) -> AudioEndpointInfo {
        AudioEndpointInfo {
            id: id.to_string(),
            name: name.to_string(),
            flow,
            is_default,
            sample_rate: 48_000,
            channels: 2,
        }
    }

    #[test]
    fn exact_id_wins_over_name_match() {
        let endpoints = vec![
            endpoint("wasapi:a", EndpointFlow::Render, "Voicemeeter Input", true),
            endpoint(
                "wasapi:b",
                EndpointFlow::Render,
                "Voicemeeter AUX Input",
                false,
            ),
        ];
        let chosen = select_device(&endpoints, EndpointFlow::Render, "wasapi:b").expect("exact");
        assert_eq!(chosen.id, "wasapi:b");
    }

    #[test]
    fn name_substring_matches_case_insensitively() {
        let endpoints = vec![endpoint(
            "wasapi:b",
            EndpointFlow::Render,
            "Voicemeeter AUX Input",
            false,
        )];
        let chosen = select_device(&endpoints, EndpointFlow::Render, "aux").expect("name");
        assert_eq!(chosen.id, "wasapi:b");
    }

    #[test]
    fn missing_name_never_falls_back_to_default() {
        let endpoints = vec![endpoint(
            "wasapi:default",
            EndpointFlow::Render,
            "Speakers",
            true,
        )];
        assert!(select_device(&endpoints, EndpointFlow::Render, "missing").is_err());
    }

    #[test]
    fn capture_is_preferred_over_same_named_loopback() {
        let endpoints = vec![
            endpoint(
                "wasapi:loop",
                EndpointFlow::Loopback,
                "Voicemeeter Out B1",
                false,
            ),
            endpoint(
                "wasapi:cap",
                EndpointFlow::Capture,
                "Voicemeeter Out B1",
                false,
            ),
        ];
        let chosen = select_device(&endpoints, EndpointFlow::Capture, "Out B1").expect("capture");
        assert_eq!(chosen.flow, EndpointFlow::Capture);
        assert_eq!(chosen.id, "wasapi:cap");
    }

    #[test]
    fn loopback_name_is_selectable_as_an_input_source() {
        let endpoints = vec![endpoint(
            "wasapi:loop",
            EndpointFlow::Loopback,
            "Voicemeeter Out B1",
            false,
        )];
        let chosen = select_device(&endpoints, EndpointFlow::Capture, "Out B1").expect("loopback");
        assert_eq!(chosen.flow, EndpointFlow::Loopback);
    }
}
