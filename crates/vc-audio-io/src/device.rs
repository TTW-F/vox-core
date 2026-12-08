//! Active endpoint enumeration and pure, unit-testable matching helpers.
//!
//! All COM interaction lives behind `Result`; an endpoint whose id, friendly
//! name or mix format cannot be read is skipped silently rather than panicking.

#![allow(unsafe_code)]

use crate::error::AudioIoError;
use crate::{AudioEndpointInfo, EndpointFlow};
use std::ffi::c_void;
use std::ptr::{null, null_mut};

use windows::core::{Interface, GUID, HRESULT};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    eCapture, eConsole, eRender, EDataFlow, IAudioClient, IMMDevice, IMMDeviceCollection,
    IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED, STGM_READ,
};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;

/// VT_LPWSTR tag of a `PROPVARIANT` holding a wide string.
const VT_LPWSTR: u16 = 31;

/// Minimal mirror of the COM `PROPVARIANT` layout needed to read a friendly
/// name without the locked-off `Win32_System_Variant` feature. Only the
/// `pwszVal` union member (offset 8 on 64-bit) is interpreted.
#[repr(C)]
struct RawPropVariant {
    vt: u16,
    reserved: [u16; 3],
    pwsz: *const u16,
}

/// Enumerate every active capture and render endpoint.
///
/// Render endpoints are returned with [`EndpointFlow::Render`]; use
/// [`loopback_view`] to obtain the loopback capture view of a render endpoint.
pub fn enumerate_active() -> Result<Vec<AudioEndpointInfo>, AudioIoError> {
    // Pair this CoInitializeEx with CoUninitialize when the guard drops.
    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    if hr.is_err() {
        return Err(AudioIoError::Com(hr.into()));
    }
    let _com = ComGuard;

    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };

    let default_capture = default_endpoint_id(&enumerator, eCapture).ok();
    let default_render = default_endpoint_id(&enumerator, eRender).ok();

    let mut endpoints = Vec::new();
    collect(
        eCapture,
        EndpointFlow::Capture,
        default_capture.as_deref(),
        &enumerator,
        &mut endpoints,
    )?;
    collect(
        eRender,
        EndpointFlow::Render,
        default_render.as_deref(),
        &enumerator,
        &mut endpoints,
    )?;

    Ok(endpoints)
}

/// Pure mapping: render endpoints re-interpreted as loopback capture views.
pub fn loopback_view(render: &[AudioEndpointInfo]) -> Vec<AudioEndpointInfo> {
    render
        .iter()
        .map(|info| AudioEndpointInfo {
            flow: EndpointFlow::Loopback,
            ..info.clone()
        })
        .collect()
}

/// Case-insensitive substring match against a friendly name. Pure function.
pub fn name_matches(name: &str, pattern: &str) -> bool {
    let needle = pattern.trim();
    if needle.is_empty() {
        return true;
    }
    name.to_lowercase().contains(&needle.to_lowercase())
}

/// Find an endpoint by its stable WASAPI id. Pure function.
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

/// Resolve a live device by its stable WASAPI id, scanning both directions.
pub(crate) fn find_by_device_id(requested_id: &str) -> Result<IMMDevice, AudioIoError> {
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };

    for flow in [eCapture, eRender] {
        let devices: IMMDeviceCollection =
            unsafe { enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)? };
        let count = unsafe { devices.GetCount()? };
        for index in 0..count {
            let device = unsafe { devices.Item(index)? };
            if let Ok(device_id) = unsafe { device_id_of(&device) } {
                if device_id == requested_id {
                    return Ok(device);
                }
            }
        }
    }
    Err(AudioIoError::DeviceNotFound(requested_id.to_string()))
}

fn collect(
    flow: EDataFlow,
    tag: EndpointFlow,
    default_id: Option<&str>,
    enumerator: &IMMDeviceEnumerator,
    out: &mut Vec<AudioEndpointInfo>,
) -> Result<(), AudioIoError> {
    let devices: IMMDeviceCollection =
        unsafe { enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)? };
    let count = match unsafe { devices.GetCount() } {
        Ok(count) => count,
        Err(_) => return Ok(()),
    };

    for index in 0..count {
        let device = match unsafe { devices.Item(index) } {
            Ok(device) => device,
            Err(_) => continue,
        };
        let id = match unsafe { device_id_of(&device) } {
            Ok(id) => id,
            Err(_) => continue,
        };
        let name = unsafe { friendly_name(&device) }.unwrap_or_else(|| id.clone());
        let Some((sample_rate, channels)) = mix_format(&device) else {
            continue;
        };
        let is_default = default_id.is_some_and(|default| default == id);

        out.push(AudioEndpointInfo {
            id,
            name,
            flow: tag,
            is_default,
            sample_rate,
            channels,
        });
    }
    Ok(())
}

fn default_endpoint_id(
    enumerator: &IMMDeviceEnumerator,
    flow: EDataFlow,
) -> Result<String, AudioIoError> {
    let device = unsafe { enumerator.GetDefaultAudioEndpoint(flow, eConsole)? };
    unsafe { device_id_of(&device) }
}

/// Read the mix format the endpoint exposes in shared mode. Returns `None`
/// for any endpoint whose format cannot be read or is degenerate.
fn mix_format(device: &IMMDevice) -> Option<(u32, u16)> {
    let client: IAudioClient = unsafe { activate(device).ok()? };
    let format_ptr = unsafe { client.GetMixFormat() }.ok()?;
    if format_ptr.is_null() {
        return None;
    }
    // SAFETY: `GetMixFormat` returns a CoTaskMem-owned WAVEFORMATEX that stays
    // valid until freed; the fields are read before the free below.
    let format = unsafe { &*format_ptr };
    let sample_rate = format.nSamplesPerSec;
    let channels = format.nChannels;
    unsafe { CoTaskMemFree(Some(format_ptr as *const c_void)) };

    if sample_rate == 0 || channels == 0 {
        None
    } else {
        Some((sample_rate, channels))
    }
}

/// Activate a COM interface on the endpoint without the windows-crate wrapper,
/// which is gated behind the locked-off `Win32_System_Variant` feature.
///
/// # Safety
///
/// `T` must be an interface retrievable from `IMMDevice`; the activation
/// parameters slot is passed null, which is the documented non-loopback case.
pub(crate) unsafe fn activate<T: Interface>(device: &IMMDevice) -> Result<T, AudioIoError> {
    let raw = Interface::as_raw(device);
    // SAFETY: the IMMDevice vtable layout after IUnknown is Activate (slot 3),
    // OpenPropertyStore (4), GetId (5). The pointer and vtable belong to `device`.
    type ActivateFn = unsafe extern "system" fn(
        *mut c_void,
        *const GUID,
        u32,
        *const c_void,
        *mut *mut c_void,
    ) -> HRESULT;
    let vtable = *(raw as *const *const ActivateFn);
    let activate: ActivateFn = *vtable.add(3);

    let mut interface_ptr: *mut c_void = null_mut();
    let hr = activate(raw, &T::IID, CLSCTX_ALL.0, null(), &mut interface_ptr);
    hr.ok()?;
    if interface_ptr.is_null() {
        return Err(AudioIoError::stream(
            "device activation returned a null interface",
        ));
    }
    Ok(windows::core::imp::from_abi(interface_ptr)?)
}

pub(crate) unsafe fn device_id_of(device: &IMMDevice) -> Result<String, AudioIoError> {
    let pwstr = device.GetId()?;
    let id = read_wide(pwstr.0);
    CoTaskMemFree(Some(pwstr.0 as *const c_void));
    if id.is_empty() {
        Err(AudioIoError::DeviceNotFound("empty device id".to_string()))
    } else {
        Ok(id)
    }
}

/// Read the PKEY_Device_FriendlyName property through the raw property store
/// vtable slot 5 (GetCount 3, GetAt 4, GetValue 5). Returns `None` on any
/// failure; the property store itself is released when `store` drops.
unsafe fn friendly_name(device: &IMMDevice) -> Option<String> {
    let store: IPropertyStore = device.OpenPropertyStore(STGM_READ).ok()?;
    let raw = Interface::as_raw(&store);
    // SAFETY: `store` is a live IPropertyStore; slot 5 is GetValue per the
    // IPropertyStore vtable order documented against Windows.
    type GetValueFn =
        unsafe extern "system" fn(*mut c_void, *const PROPERTYKEY, *mut RawPropVariant) -> HRESULT;
    let vtable = *(raw as *const *const GetValueFn);
    let get_value: GetValueFn = *vtable.add(5);

    let mut property = RawPropVariant {
        vt: 0,
        reserved: [0; 3],
        pwsz: null(),
    };
    let hr = get_value(raw, &PKEY_Device_FriendlyName, &mut property);
    if hr.is_err() || property.vt != VT_LPWSTR || property.pwsz.is_null() {
        return None;
    }
    Some(read_wide(property.pwsz))
}

unsafe fn read_wide(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut length = 0usize;
    while *ptr.add(length) != 0 {
        length += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(ptr, length))
}

struct ComGuard;

impl Drop for ComGuard {
    fn drop(&mut self) {
        // SAFETY: paired with the CoInitializeEx performed in `enumerate_active`.
        unsafe { CoUninitialize() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_endpoints() -> Vec<AudioEndpointInfo> {
        vec![
            AudioEndpointInfo {
                id: "capture-default".to_string(),
                name: "Microphone Array".to_string(),
                flow: EndpointFlow::Capture,
                is_default: true,
                sample_rate: 48_000,
                channels: 2,
            },
            AudioEndpointInfo {
                id: "render-voicemeeter".to_string(),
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
        assert!(find_by_id(&list, "render-voicemeeter").is_some());
        assert!(find_by_id(&list, "missing").is_none());
    }

    #[test]
    fn substring_match_is_case_insensitive() {
        let list = sample_endpoints();
        let hits = find_by_name_substring(&list, "voicemeeter");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "render-voicemeeter");
        assert!(name_matches("Voicemeeter VAIO", "VAIO"));
        assert!(name_matches("any", ""));
    }

    #[test]
    fn loopback_view_marks_flow_without_changing_format() {
        let list = sample_endpoints();
        let render: Vec<_> = list
            .iter()
            .filter(|e| e.flow == EndpointFlow::Render)
            .cloned()
            .collect();
        let view = loopback_view(&render);
        assert_eq!(view.len(), 1);
        assert_eq!(view[0].flow, EndpointFlow::Loopback);
        assert_eq!(view[0].id, render[0].id);
        assert_eq!(view[0].sample_rate, render[0].sample_rate);
        assert_eq!(view[0].channels, render[0].channels);
    }
}
