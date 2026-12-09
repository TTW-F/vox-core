use std::path::PathBuf;

use vc_audio_io::device;
use vc_audio_io::{AudioEndpointInfo, EndpointFlow};

pub struct Args {
    pub seconds: usize,
    pub input: Option<String>,
    pub output: Option<String>,
    pub out_dir: PathBuf,
    pub process: bool,
    pub denoise: bool,
    pub walkie: bool,
    pub loopback: bool,
}

fn parse_value(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|arg| arg == flag)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

pub fn parse_args() -> Args {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let seconds = parse_value(&raw, "--seconds")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(5)
        .clamp(1, 30);
    Args {
        seconds,
        input: parse_value(&raw, "--input"),
        output: parse_value(&raw, "--output"),
        out_dir: parse_value(&raw, "--out-dir")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("bench/reports/tap")),
        process: raw.iter().any(|arg| arg == "--dsp"),
        denoise: raw.iter().any(|arg| arg == "--denoise"),
        walkie: raw.iter().any(|arg| arg == "--walkie"),
        loopback: !raw.iter().any(|arg| arg == "--no-loopback"),
    }
}

pub fn select_endpoint(
    endpoints: &[AudioEndpointInfo],
    flow: EndpointFlow,
    want: Option<&str>,
) -> Option<AudioEndpointInfo> {
    if let Some(pattern) = want {
        let hits = device::find_by_name_substring(endpoints, pattern);
        if let Some(endpoint) = hits.iter().find(|endpoint| endpoint.flow == flow) {
            return Some((*endpoint).clone());
        }
        return endpoints
            .iter()
            .find(|endpoint| endpoint.flow == flow && endpoint.id == pattern)
            .cloned();
    }
    endpoints
        .iter()
        .find(|endpoint| endpoint.flow == flow && endpoint.is_default)
        .or_else(|| endpoints.iter().find(|endpoint| endpoint.flow == flow))
        .cloned()
}

pub fn prime_render(tx: &mut rtrb::Producer<f32>, rate: u32, target_ms: u32, capacity: usize) {
    let target = ((rate as u64 * target_ms as u64 / 1000) as usize).min(capacity);
    let free = tx.slots();
    let filled = capacity.saturating_sub(free);
    for _ in filled..target {
        if tx.push(0.0).is_err() {
            break;
        }
    }
}
