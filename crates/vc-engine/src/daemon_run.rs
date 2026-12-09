//! Process bootstrap for `vc-engine daemon`: device selection, CPU sampler,
//! optional two-second self test, then the named-pipe service loop.

use std::process::ExitCode;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use vc_audio_io::{AudioEndpointInfo, EndpointFlow};

use super::daemon_view::{logical_processors, process_cpu_100ns};
use super::{Daemon, CPU_SAMPLE_INTERVAL};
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

fn select_device(
    endpoints: &[AudioEndpointInfo],
    flow: EndpointFlow,
    want: Option<&str>,
) -> Option<AudioEndpointInfo> {
    if let Some(want) = want {
        let trimmed = want.trim();
        if !trimmed.is_empty() {
            return endpoints
                .iter()
                .find(|endpoint| endpoint.flow == flow && endpoint.id == trimmed)
                .or_else(|| {
                    endpoints.iter().find(|endpoint| {
                        endpoint.flow == flow
                            && vc_audio_io::device::name_matches(&endpoint.name, trimmed)
                    })
                })
                .cloned();
        }
    }
    endpoints
        .iter()
        .find(|endpoint| endpoint.flow == flow && endpoint.is_default)
        .or_else(|| endpoints.iter().find(|endpoint| endpoint.flow == flow))
        .cloned()
}

pub fn run(args: &[String]) -> ExitCode {
    let selftest = args.iter().any(|arg| arg == "--selftest");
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

    let daemon = Daemon::new(endpoints.clone());
    spawn_cpu_monitor(&daemon);

    if let (Some(input), Some(output)) = (
        select_device(&endpoints, EndpointFlow::Capture, input_want.as_deref()),
        select_device(&endpoints, EndpointFlow::Render, output_want.as_deref()),
    ) {
        let monitor = monitor_want
            .as_deref()
            .and_then(|want| select_device(&endpoints, EndpointFlow::Render, Some(want)));
        let monitor_id = monitor.as_ref().map(|endpoint| endpoint.id.clone());
        match daemon.start_runtime(&input.id, &output.id, monitor_id.as_deref()) {
            Ok(()) => eprintln!(
                "vc-engine: 输入「{}」→ 输出「{}」{}{}",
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
            Err(error) => eprintln!("vc-engine: 启动音频流失败：{}", error.message),
        }
    } else {
        daemon.set_fault("NO_AUDIO_DEVICES", "系统中没有可用的采集/渲染端点");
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
        daemon.request_shutdown();
        return if snapshot.run_state == WireRunState::Running {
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
