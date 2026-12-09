//! Named-pipe server for `\\.\pipe\vox-core-engine-v1`.
//!
//! One client at a time. Requests are read on the session thread; responses and
//! 30 Hz telemetry share one writer thread so a slow client can never stall the
//! audio thread. The wire format is `[u32 LE length][UTF-8 JSON]`, capped at
//! 65536 bytes (docs/CONTRACTS.md §3).

use std::ffi::OsStr;
use std::fs::File;
use std::io::{Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{FromRawHandle, RawHandle};
use std::sync::Arc;

use serde_json::Value;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    GetLastError, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE,
};
use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
};

use crate::daemon::Daemon;
use crate::wire::{WireErr, WireRequest};

const PIPE_PATH: &str = r"\\.\pipe\vox-core-engine-v1";
const MAX_FRAME_BYTES: usize = 65_536;

fn wide(value: &str) -> Vec<u16> {
    OsStr::new(value).encode_wide().chain(Some(0)).collect()
}

fn write_frame(file: &mut File, payload: &[u8]) -> std::io::Result<()> {
    let length = u32::try_from(payload.len()).map_err(|_| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "frame exceeds 4 GiB")
    })?;
    file.write_all(&length.to_le_bytes())?;
    file.write_all(payload)?;
    Ok(())
}

fn read_frame(file: &mut File) -> std::io::Result<Vec<u8>> {
    let mut header = [0u8; 4];
    file.read_exact(&mut header)?;
    let length = u32::from_le_bytes(header) as usize;
    if length > MAX_FRAME_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "frame exceeds 65536 bytes",
        ));
    }
    let mut payload = vec![0u8; length];
    file.read_exact(&mut payload)?;
    Ok(payload)
}

fn open_pipe() -> Result<File, String> {
    let name = wide(PIPE_PATH);
    let handle = unsafe {
        CreateNamedPipeW(
            PCWSTR(name.as_ptr()),
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
            1,
            MAX_FRAME_BYTES as u32,
            MAX_FRAME_BYTES as u32,
            0,
            None,
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(format!("创建命名管道失败：{}", unsafe { GetLastError() }.0));
    }
    Ok(unsafe { File::from_raw_handle(handle.0 as RawHandle) })
}

fn wait_for_client(file: &File) -> bool {
    let handle = HANDLE(file_raw(file));
    let result = unsafe { ConnectNamedPipe(handle, None) };
    match result {
        Ok(()) => true,
        Err(_) => (unsafe { GetLastError() }) == ERROR_PIPE_CONNECTED,
    }
}

fn file_raw(file: &File) -> *mut core::ffi::c_void {
    use std::os::windows::io::AsRawHandle;
    file.as_raw_handle()
}

fn encode(value: &impl serde::Serialize) -> Option<Vec<u8>> {
    serde_json::to_vec(value).ok()
}

/// Strict request/response on one synchronous duplex handle. No concurrent
/// reader or writer threads: Windows named pipes deadlock if one side keeps a
/// blocking `ReadFile` pending while the other side writes, even with separate
/// duplicated handles. Telemetry is pulled by the client via `GetTelemetry`.
fn session(daemon: Arc<Daemon>, mut file: File) {
    while let Ok(payload) = read_frame(&mut file) {
        let request = match serde_json::from_slice::<WireRequest>(&payload) {
            Ok(request) => request,
            Err(error) => {
                if let Some(frame) = encode(&WireErr::new(
                    "BAD_REQUEST",
                    format!("无法解析请求：{error}"),
                )) {
                    let _ = write_frame(&mut file, &frame);
                }
                continue;
            }
        };
        let response: Value = match daemon.handle(request) {
            Ok(ok) => serde_json::to_value(ok).unwrap_or_else(|_| {
                serde_json::json!({"ok": false, "code": "SERIALIZE_FAILED", "message": "快照序列化失败"})
            }),
            Err(error) => serde_json::to_value(error).unwrap_or_else(|_| {
                serde_json::json!({"ok": false, "code": "SERIALIZE_FAILED", "message": "错误序列化失败"})
            }),
        };
        if let Ok(frame) = serde_json::to_vec(&response) {
            if write_frame(&mut file, &frame).is_err() {
                break;
            }
        }
        if daemon.shutdown_requested() {
            break;
        }
    }
}

pub fn serve(daemon: Arc<Daemon>) -> Result<(), String> {
    while !daemon.shutdown_requested() {
        let file = open_pipe()?;
        if !wait_for_client(&file) {
            continue;
        }
        session(Arc::clone(&daemon), file);
    }
    Ok(())
}
