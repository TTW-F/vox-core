//! Named-pipe client for `\\.\pipe\vox-core-engine-v1`.
//!
//! Wire format (docs/CONTRACTS.md §3): `[u32 little-endian length][UTF-8 JSON]`.
//! Requests are strictly serialised on the same synchronous handle: write one
//! frame, then read one frame. No background reader is kept pending, because a
//! blocking read on a Windows named pipe also blocks the next write.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use serde_json::Value;
use tauri::State;

const PIPE_PATH: &str = r"\\.\pipe\vox-core-engine-v1";
const MAX_FRAME_BYTES: usize = 65_536;

struct Connection {
    file: File,
}

type Shared = Arc<Mutex<Option<Connection>>>;

/// Lazily connects and keeps the single synchronous pipe alive.
#[derive(Clone, Default)]
pub struct EngineClient {
    connection: Shared,
}

fn write_frame(file: &mut File, payload: &[u8]) -> Result<(), String> {
    let length = u32::try_from(payload.len()).map_err(|_| "请求帧超过 4 GiB".to_string())?;
    file.write_all(&length.to_le_bytes())
        .map_err(|error| error.to_string())?;
    file.write_all(payload).map_err(|error| error.to_string())?;
    Ok(())
}

fn read_frame(file: &mut File) -> Result<Vec<u8>, String> {
    let mut header = [0u8; 4];
    file.read_exact(&mut header)
        .map_err(|error| error.to_string())?;
    let length = u32::from_le_bytes(header) as usize;
    if length > MAX_FRAME_BYTES {
        return Err("引擎帧超过 65536 字节".to_string());
    }
    let mut payload = vec![0u8; length];
    file.read_exact(&mut payload)
        .map_err(|error| error.to_string())?;
    Ok(payload)
}

fn connect() -> Result<Connection, String> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(PIPE_PATH)
        .map_err(|error| format!("无法连接 vc-engine：{error}"))?;
    Ok(Connection { file })
}

impl EngineClient {
    fn request(&self, request: Value) -> Result<Value, String> {
        let payload = serde_json::to_vec(&request).map_err(|error| error.to_string())?;
        let mut guard = self
            .connection
            .lock()
            .map_err(|_| "引擎连接状态已损坏".to_string())?;
        if guard.is_none() {
            *guard = Some(connect()?);
        }
        let connection = guard.as_mut().ok_or_else(|| "引擎连接不可用".to_string())?;
        if let Err(error) = write_frame(&mut connection.file, &payload) {
            *guard = None;
            return Err(error);
        }
        loop {
            let payload = match read_frame(&mut connection.file) {
                Ok(payload) => payload,
                Err(error) => {
                    *guard = None;
                    return Err(format!("vc-engine 无响应：{error}"));
                }
            };
            let value = serde_json::from_slice::<Value>(&payload)
                .map_err(|error| format!("引擎响应不是合法 JSON：{error}"))?;
            // Legacy builds pushed events; skip them until the answer arrives.
            if value.get("type").is_some() {
                continue;
            }
            return Ok(value);
        }
    }
}

/// Forwards one `ClientRequest` and returns the engine's JSON response.
///
/// The pipe read blocks, so it always runs on a blocking worker rather than
/// the WebView main thread.
#[tauri::command]
pub async fn engine_request(
    client: State<'_, EngineClient>,
    request: Value,
) -> Result<Value, String> {
    let client = client.inner().clone();
    tauri::async_runtime::spawn_blocking(move || client.request(request))
        .await
        .map_err(|error| format!("引擎请求线程失败：{error}"))?
}
