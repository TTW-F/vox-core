//! Voice registry commands kept out of the main daemon file.

use std::path::Path;

use super::voice_store;
use super::{lock, Daemon, WireErr};
use crate::wire::{WireModelKind, WireVoice};

impl Daemon {
    pub(super) fn wire_voices(&self) -> Vec<WireVoice> {
        if self.ai.is_none() {
            return Vec::new();
        }
        let mut voices = vec![WireVoice {
            schema_version: 1,
            voice_id: "builtin-meanvc2".to_string(),
            display_name: "内置·清澈".to_string(),
            model_kind: WireModelKind::MeanVc2,
            embedding_dim: 256,
            default_pitch_shift_semitones: 0.0,
            hotkey: None,
            built_in: true,
            reference_seconds: None,
        }];
        for record in lock(&self.voices).iter() {
            voices.push(WireVoice {
                schema_version: 1,
                voice_id: record.voice_id.clone(),
                display_name: record.display_name.clone(),
                model_kind: WireModelKind::MeanVc2,
                embedding_dim: 256,
                default_pitch_shift_semitones: 0.0,
                hotkey: None,
                built_in: false,
                reference_seconds: record.reference_seconds,
            });
        }
        voices
    }

    pub(super) fn import_voice(&self, display_name: &str, source: &str) -> Result<(), WireErr> {
        let record = voice_store::import(display_name, Path::new(source))
            .map_err(|message| WireErr::new("VOICE_IMPORT_FAILED", message))?;
        let speaker = voice_store::speaker_path(&record)
            .ok_or_else(|| WireErr::new("VOICE_IMPORT_FAILED", "音色 embedding 丢失"))?;
        *lock(&self.speaker_override) = Some(speaker);
        *lock(&self.active_voice) = Some(record.voice_id.clone());
        lock(&self.voices).push(record);
        self.restart_runtime();
        Ok(())
    }

    pub(super) fn select_voice(&self, voice_id: &str) -> Result<(), WireErr> {
        if self.ai.is_none() {
            return Err(WireErr::new("VOICE_NOT_LOADED", "当前进程未加载变声模型"));
        }
        if voice_id == "builtin-meanvc2" {
            *lock(&self.speaker_override) = None;
            *lock(&self.active_voice) = Some(voice_id.to_string());
            self.restart_runtime();
            return Ok(());
        }
        let record = lock(&self.voices)
            .iter()
            .find(|record| record.voice_id == voice_id)
            .cloned()
            .ok_or_else(|| {
                WireErr::new(
                    "VOICE_NOT_LOADED",
                    format!("音色 {voice_id} 不存在或尚未导入"),
                )
            })?;
        let speaker = voice_store::speaker_path(&record)
            .ok_or_else(|| WireErr::new("VOICE_NOT_LOADED", "音色 embedding 文件丢失"))?;
        *lock(&self.speaker_override) = Some(speaker);
        *lock(&self.active_voice) = Some(record.voice_id);
        self.restart_runtime();
        Ok(())
    }

    pub(super) fn rename_voice(&self, voice_id: &str, display_name: &str) -> Result<(), WireErr> {
        let name = display_name.trim();
        if name.is_empty() || name.chars().count() > 24 {
            return Err(WireErr::new(
                "VOICE_RENAME_FAILED",
                "音色名称需为 1–24 个字符",
            ));
        }
        let mut records = lock(&self.voices);
        let record = records
            .iter_mut()
            .find(|record| record.voice_id == voice_id)
            .ok_or_else(|| WireErr::new("VOICE_NOT_LOADED", "内置音色不可重命名"))?;
        record.display_name = name.to_string();
        let snapshot = records.clone();
        drop(records);
        voice_store::save(&snapshot).map_err(|message| WireErr::new("VOICE_RENAME_FAILED", message))
    }

    pub(super) fn delete_voice(&self, voice_id: &str) -> Result<(), WireErr> {
        let mut records = lock(&self.voices);
        let Some(index) = records
            .iter()
            .position(|record| record.voice_id == voice_id)
        else {
            return Err(WireErr::new("VOICE_NOT_LOADED", "内置音色不可删除"));
        };
        let removed = records.remove(index);
        let snapshot = records.clone();
        drop(records);
        if let Ok(path) = Path::new(&removed.speaker).canonicalize() {
            let _ = std::fs::remove_file(path);
        }
        if lock(&self.active_voice).as_deref() == Some(voice_id) {
            *lock(&self.speaker_override) = None;
            *lock(&self.active_voice) = Some("builtin-meanvc2".to_string());
            self.restart_runtime();
        }
        voice_store::save(&snapshot).map_err(|message| WireErr::new("VOICE_DELETE_FAILED", message))
    }
}
