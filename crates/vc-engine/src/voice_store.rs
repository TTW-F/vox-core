//! Local voice registry + one-shot WavLM speaker extraction.
//!
//! The resident engine never loads WavLM. `ImportVoice` launches a separate
//! Python process, waits for a 256-dim f32 embedding, then hot-swaps the
//! MeanVC2 speaker conditioning and restarts the audio runtime.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

const MAX_NAME_CHARS: usize = 24;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceRecord {
    pub voice_id: String,
    pub display_name: String,
    pub speaker: String,
    pub reference_seconds: Option<f32>,
}

fn root() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("vox-core")
}

fn registry_path() -> PathBuf {
    root().join("voices.json")
}

pub fn load() -> Vec<VoiceRecord> {
    let Ok(text) = std::fs::read_to_string(registry_path()) else {
        return Vec::new();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

pub(super) fn save(records: &[VoiceRecord]) -> Result<(), String> {
    let path = registry_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| format!("创建音色目录失败：{error}"))?;
    }
    let text = serde_json::to_string_pretty(records)
        .map_err(|error| format!("音色索引序列化失败：{error}"))?;
    std::fs::write(path, text).map_err(|error| format!("音色索引写入失败：{error}"))
}

fn python_path() -> Option<PathBuf> {
    let explicit = std::env::var_os("VOX_EXTRACTOR_PYTHON").map(PathBuf::from);
    if explicit.as_ref().is_some_and(|path| path.is_file()) {
        return explicit;
    }
    let installed = root()
        .join("extractor-venv")
        .join("Scripts")
        .join("python.exe");
    installed.is_file().then_some(installed)
}

fn script_path() -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("VOX_EXTRACT_SCRIPT") {
        let path = PathBuf::from(explicit);
        if path.is_file() {
            return Some(path);
        }
    }
    let installed = root().join("extract_voice.py");
    if installed.is_file() {
        return Some(installed);
    }
    let cwd = std::env::current_dir().ok()?;
    for ancestor in cwd.ancestors().take(4) {
        let path = ancestor
            .join("models")
            .join("scripts")
            .join("extract_voice.py");
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

fn upstream_path() -> PathBuf {
    std::env::var_os("VOX_MEANVC2_UPSTREAM")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"D:\AAA-BianShen-wt\MeanVC2-upstream"))
}

/// Whether the clone button can honestly be enabled.
pub fn available() -> bool {
    python_path().is_some()
        && script_path().is_some()
        && upstream_path()
            .join("preprocess")
            .join("ckpts")
            .join("wavlm_large_finetune.pth")
            .is_file()
}

pub fn import(display_name: &str, source: &Path) -> Result<VoiceRecord, String> {
    let name = display_name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err("音色名称需为 1–24 个字符".to_string());
    }
    if !source.is_file() {
        return Err(format!("参考音频不存在：{}", source.display()));
    }
    let python = python_path().ok_or_else(|| {
        "音色提取器未安装：缺少 %LOCALAPPDATA%\\vox-core\\extractor-venv".to_string()
    })?;
    let script = script_path().ok_or_else(|| "找不到 extract_voice.py".to_string())?;
    let upstream = upstream_path();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let voice_id = format!("clone-{stamp}");
    let out = root().join("voices").join(format!("{voice_id}.f32bin"));
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|error| format!("创建音色目录失败：{error}"))?;
    }

    let output = Command::new(&python)
        .arg(&script)
        .arg("--source")
        .arg(source)
        .arg("--out")
        .arg(&out)
        .arg("--upstream")
        .arg(&upstream)
        .output()
        .map_err(|error| format!("启动音色提取器失败：{error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tail = stderr.lines().rev().take(6).collect::<Vec<_>>().join(" | ");
        return Err(format!("音色提取失败：{tail}"));
    }
    if !out.is_file() {
        return Err("音色提取器没有产出 embedding 文件".to_string());
    }

    let record = VoiceRecord {
        voice_id,
        display_name: name.to_string(),
        speaker: out.display().to_string(),
        reference_seconds: None,
    };
    let mut records = load();
    records.retain(|existing| existing.display_name != name);
    records.push(record.clone());
    save(&records)?;
    Ok(record)
}

pub fn speaker_path(record: &VoiceRecord) -> Option<PathBuf> {
    let path = PathBuf::from(&record.speaker);
    path.is_file().then_some(path)
}
