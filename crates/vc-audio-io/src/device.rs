//! Active endpoint enumeration and pure, unit-testable matching helpers.
//!
//! Device discovery now goes through cpal instead of a hand-rolled COM vtable.
//! cpal returns a stable `DeviceId` for every endpoint, which is the value
//! stored in the routing snapshot and persisted across restarts.

use crate::error::AudioIoError;
use crate::{AudioEndpointInfo, EndpointFlow};
use cpal::traits::{DeviceTrait, HostTrait};
use cpal::{DeviceId, SupportedStreamConfig};

/// Enumerate every active capture and render endpoint.
///
/// The returned list contains the physical capture endpoints (`Capture`) and,
/// for every render endpoint, both the playback view (`Render`) and the
/// loopback-capture view (`Loopback`). cpal enables WASAPI loopback natively
/// when an output device is opened as an input stream.
pub fn enumerate_active() -> Result<Vec<AudioEndpointInfo>, AudioIoError> {
    let host = cpal::default_host();
    let default_input = host.default_input_device().and_then(|d| d.id().ok());
    let default_output = host.default_output_device().and_then(|d| d.id().ok());

    let mut endpoints = Vec::new();
    for device in host.input_devices()? {
        if let Some(info) = describe(&device, EndpointFlow::Capture, default_input.as_ref()) {
            endpoints.push(info);
        }
    }
    for device in host.output_devices()? {
        if let Some(info) = describe(&device, EndpointFlow::Render, default_output.as_ref()) {
            endpoints.push(info.clone());
            endpoints.push(loopback_view(&info));
        }
    }
    Ok(endpoints)
}

/// Pure mapping: one render endpoint re-interpreted as a loopback capture view.
pub fn loopback_view(render: &AudioEndpointInfo) -> AudioEndpointInfo {
    AudioEndpointInfo {
        flow: EndpointFlow::Loopback,
        is_default: false,
        ..render.clone()
    }
}

/// Case-insensitive substring match against a friendly name. Pure function.
pub fn name_matches(name: &str, pattern: &str) -> bool {
    let needle = pattern.trim();
    if needle.is_empty() {
        return true;
    }
    name.to_lowercase().contains(&needle.to_lowercase())
}

/// Find an endpoint by its stable cpal id. Pure function.
pub fn find_by_id<'a>(
    endpoints: &'a [AudioEndpointInfo],
    id: &str,
) -> Option<&'a AudioEndpointInfo> {
    endpoints.iter().find(|info| info.id == id)
}

/// Find endpoints whose friendly name contains the pattern (case-insensitive).
/// Pure function; no device access involved.
pub fn find_by_name_substring<'a>(
    endpoints: &'a [AudioEndpointInfo],
    pattern: &str,
) -> Vec<&'a AudioEndpointInfo> {
    endpoints
        .iter()
        .filter(|info| name_matches(&info.name, pattern))
        .collect()
}

fn describe(
    device: &cpal::Device,
    flow: EndpointFlow,
    default: Option<&DeviceId>,
) -> Option<AudioEndpointInfo> {
    let id = device.id().ok()?;
    let name = device
        .description()
        .map(|description| description.name().to_string())
        .unwrap_or_else(|_| device.to_string());
    let supported = match flow {
        EndpointFlow::Capture => device.default_input_config(),
        EndpointFlow::Render => device.default_output_config(),
        EndpointFlow::Loopback => return None,
    }
    .ok()?;

    Some(AudioEndpointInfo {
        id: id.to_string(),
        name,
        flow,
        is_default: default.is_some_and(|default| default == &id),
        sample_rate: supported.sample_rate(),
        channels: supported.channels(),
    })
}

/// Parse and resolve a cpal device id. The engine only ever passes ids that
/// came out of [`enumerate_active`], so a parse failure means the device
/// disappeared or the persisted routing is stale; both are hard errors.
pub(crate) fn find_by_device_id(device_id: &str) -> Result<cpal::Device, AudioIoError> {
    let parsed: DeviceId = device_id
        .parse()
        .map_err(|_| AudioIoError::DeviceNotFound(device_id.to_string()))?;
    cpal::default_host()
        .device_by_id(&parsed)
        .ok_or_else(|| AudioIoError::DeviceNotFound(device_id.to_string()))
}

/// Default stream format used for endpoint metadata.
pub(crate) fn supported_config(
    device: &cpal::Device,
    flow: EndpointFlow,
) -> Result<SupportedStreamConfig, AudioIoError> {
    match flow {
        EndpointFlow::Capture => Ok(device.default_input_config()?),
        EndpointFlow::Render | EndpointFlow::Loopback => Ok(device.default_output_config()?),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_endpoints() -> Vec<AudioEndpointInfo> {
        vec![
            AudioEndpointInfo {
                id: "wasapi:capture-default".to_string(),
                name: "Microphone Array".to_string(),
                flow: EndpointFlow::Capture,
                is_default: true,
                sample_rate: 48_000,
                channels: 1,
            },
            AudioEndpointInfo {
                id: "wasapi:render-voicemeeter".to_string(),
                name: "Voicemeeter VAIO".to_string(),
                flow: EndpointFlow::Render,
                is_default: false,
                sample_rate: 44_100,
                channels: 2,
            },
        ]
    }

    #[test]
    fn find_by_id_matches_stable_id_only() {
        let list = sample_endpoints();
        assert!(find_by_id(&list, "wasapi:render-voicemeeter").is_some());
        assert!(find_by_id(&list, "render-voicemeeter").is_none());
        assert!(find_by_id(&list, "missing").is_none());
    }

    #[test]
    fn substring_match_is_case_insensitive() {
        let list = sample_endpoints();
        let hits = find_by_name_substring(&list, "voicemeeter");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "wasapi:render-voicemeeter");
        assert!(name_matches("Voicemeeter VAIO", "VAIO"));
        assert!(name_matches("any", ""));
    }

    #[test]
    fn loopback_view_marks_flow_without_changing_format() {
        let list = sample_endpoints();
        let render = list
            .iter()
            .find(|endpoint| endpoint.flow == EndpointFlow::Render)
            .expect("render endpoint");
        let view = loopback_view(render);
        assert_eq!(view.flow, EndpointFlow::Loopback);
        assert_eq!(view.id, render.id);
        assert_eq!(view.sample_rate, render.sample_rate);
        assert_eq!(view.channels, render.channels);
        assert!(!view.is_default);
    }
}
