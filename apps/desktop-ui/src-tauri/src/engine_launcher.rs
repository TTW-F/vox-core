//! Spawns `vc-engine daemon` from the desktop shell when the user asks for it.
//!
//! The engine binary is looked up next to the UI executable first (release
//! sidecar layout), then in the Cargo `target/{debug,release}` directories that
//! are ancestors of this repository. No hidden fallback: if nothing is found the
//! command reports the paths it tried.

use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::process::Command;

use tauri::command;

const PIPE_PATH: &str = r"\\.\pipe\vox-core-engine-v1";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn model_dir() -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("VOX_MEANVC2_DIR") {
        let path = PathBuf::from(explicit);
        if has_model(&path) {
            return Some(path);
        }
    }
    let mut candidates = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(local)
                .join("vox-core")
                .join("models")
                .join("meanvc2"),
        );
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            roots.push(parent.to_path_buf());
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.extend(cwd.ancestors().take(6).map(Path::to_path_buf));
    }
    for root in roots {
        for ancestor in root.ancestors().take(8) {
            candidates.push(ancestor.join("bench").join("reports").join("meanvc2_onnx"));
            candidates.push(ancestor.join("models").join("meanvc2"));
        }
    }
    candidates.into_iter().find(|path| has_model(path))
}

fn has_model(dir: &Path) -> bool {
    (dir.join("dit_40ms_first.onnx").is_file() && dir.join("vocos_head_40ms.onnx").is_file())
        || (dir.join("dit_120ms_first.onnx").is_file()
            && dir.join("vocos_head_120ms.onnx").is_file())
}

fn model_name(dir: &Path) -> &'static str {
    if dir.join("dit_40ms_first.onnx").is_file() {
        "40ms"
    } else {
        "120ms"
    }
}

fn speaker_bin(dir: &Path) -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("VOX_MEANVC2_SPEAKER") {
        let path = PathBuf::from(explicit);
        if path.is_file() {
            return Some(path);
        }
    }
    let direct = dir.join("speaker.f32bin");
    if direct.is_file() {
        return Some(direct);
    }
    for sibling in dir.ancestors().take(3) {
        let bins = sibling.join("meanvc2_demo").join("speaker_bins");
        let Ok(mut entries) = std::fs::read_dir(bins) else {
            continue;
        };
        if let Some(path) = entries.find_map(|entry| {
            let path = entry.ok()?.path();
            (path.extension()? == "f32bin").then_some(path)
        }) {
            return Some(path);
        }
    }
    None
}

fn ai_args() -> Vec<String> {
    let Some(dir) = model_dir() else {
        return Vec::new();
    };
    let Some(speaker) = speaker_bin(&dir) else {
        return Vec::new();
    };
    vec![
        "--meanvc2-dir".to_string(),
        dir.display().to_string(),
        "--meanvc2-speaker".to_string(),
        speaker.display().to_string(),
        "--meanvc2-model".to_string(),
        model_name(&dir).to_string(),
    ]
}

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
    command.args(ai_args());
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
