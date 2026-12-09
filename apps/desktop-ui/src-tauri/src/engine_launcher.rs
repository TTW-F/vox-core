//! Spawns `vc-engine daemon` from the desktop shell when the user asks for it.
//!
//! The engine binary is looked up next to the UI executable first (release
//! sidecar layout), then in the Cargo `target/{debug,release}` directories that
//! are ancestors of this repository. No hidden fallback: if nothing is found the
//! command reports the paths it tried.

use std::fs::OpenOptions;
use std::path::PathBuf;
use std::process::Command;

use tauri::command;

const PIPE_PATH: &str = r"\\.\pipe\vox-core-engine-v1";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn candidates() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(explicit) = std::env::var_os("VOX_ENGINE_BIN") {
        paths.push(PathBuf::from(explicit));
    }

    if let Ok(current) = std::env::current_exe() {
        if let Some(dir) = current.parent() {
            paths.push(dir.join("vc-engine.exe"));
        }
        for ancestor in current.ancestors().skip(1).take(6) {
            paths.push(ancestor.join("target").join("debug").join("vc-engine.exe"));
            paths.push(
                ancestor
                    .join("target")
                    .join("release")
                    .join("vc-engine.exe"),
            );
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        for ancestor in cwd.ancestors().take(5) {
            paths.push(ancestor.join("target").join("debug").join("vc-engine.exe"));
            paths.push(
                ancestor
                    .join("target")
                    .join("release")
                    .join("vc-engine.exe"),
            );
        }
    }

    paths
}

fn pipe_available() -> bool {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(PIPE_PATH)
        .is_ok()
}

/// Starts the engine daemon once. Returns the executable path for the UI log.
#[command]
pub fn start_engine() -> Result<String, String> {
    if pipe_available() {
        return Ok("vc-engine 已在运行".to_string());
    }

    let Some(path) = candidates()
        .into_iter()
        .find(|candidate| candidate.is_file())
    else {
        return Err("找不到 vc-engine.exe：请先运行 cargo build -p vc-engine".to_string());
    };

    let mut command = Command::new(&path);
    command.arg("daemon");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
        .spawn()
        .map_err(|error| format!("启动 {} 失败：{error}", path.display()))?;
    Ok(path.display().to_string())
}
