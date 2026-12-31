// 多预设库服务 + 会话级作者注(Author's Note)存储(L2 中层 · services):
// - 多预设库持久化在 data/presets/index.json 与 data/presets/<id>.json;
// - 会话级作者注持久化在 data/author_notes.json(按 session_id 索引);
// - 全部采用原子写入(utils::fs::atomic_write),与既有 SQLite 表零冲突。
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::parsing::st_preset::{ensure_pinned_identifiers, AuthorNoteConfig, StPresetDocument};
use crate::utils::fs_atomic::write_atomic as atomic_write;

/// 面板只传现有条目的开关，不接收提示词、顺序或其他设置。
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromptSwitches {
    character_id: String,
    updated_at: i64,
    changes: Vec<crate::parsing::st_preset::StPromptOrderEntry>,
}

/// 预设库列表摘要项
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PresetLibraryMeta {
    pub id: String,
    pub name: String,
    pub updated_at: i64,
    pub prompt_count: usize,
    pub has_sampling: bool,
    pub is_active: bool,
}

/// 单个预设库条目(含完整无损 StPresetDocument)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetLibraryEntry {
    pub id: String,
    pub name: String,
    pub updated_at: i64,
    pub document: StPresetDocument,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PresetIndexFile {
    #[serde(default)]
    active_id: Option<String>,
    /// 首次主动选择后，生效项只由索引指定。None 表示用户选择了自带预设。
    #[serde(default)]
    selection_explicit: bool,
    #[serde(default)]
    items: Vec<PresetIndexItem>,
    /// 单卡专属预设绑定：`character_id -> preset_id`（切卡自动生效，不污染全局预设）
    #[serde(default)]
    character_bindings: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PresetIndexItem {
    id: String,
    name: String,
    updated_at: i64,
    prompt_count: usize,
    has_sampling: bool,
}

/// 多预设库 + 会话级作者注服务
pub struct PresetLibraryService {
    presets_dir: PathBuf,
    author_notes_path: PathBuf,
    index: PresetIndexFile,
    author_notes: HashMap<String, AuthorNoteConfig>,
}

impl PresetLibraryService {
    pub fn new(data_dir: &Path) -> Self {
        let presets_dir = data_dir.join("presets");
        let author_notes_path = data_dir.join("author_notes.json");
        let index = load_index(&presets_dir);
        let author_notes = load_author_notes(&author_notes_path);
        Self {
            presets_dir,
            author_notes_path,
            index,
            author_notes,
        }
    }

    /// 老安装仍按其保存的当前预设启动。用户明确切换后，索引是唯一选择记录。
    pub(super) fn selected_entry(data_dir: &Path) -> Option<Option<PresetLibraryEntry>> {
        let presets_dir = data_dir.join("presets");
        let index = load_index(&presets_dir);
        if !index.selection_explicit {
            return None;
        }
        let Some(id) = index.active_id.as_deref() else {
            return Some(None);
        };
        if !index.items.iter().any(|entry| entry.id == id) {
            return Some(None);
        }
        Some(Self::read_entry(&presets_dir, id).ok())
    }

    pub fn active_id(&self) -> Option<&str> {
        self.index.active_id.as_deref()
    }

    pub fn character_bindings(&self) -> &HashMap<String, String> {
        &self.index.character_bindings
    }

    pub fn bound_preset_id(&self, character_id: &str) -> Option<&str> {
        self.index
            .character_bindings
            .get(character_id.trim())
            .map(String::as_str)
    }

    pub fn bind_character(
        &mut self,
        character_id: &str,
        preset_id: Option<&str>,
    ) -> Result<(), String> {
        let cid = character_id.trim();
        if cid.is_empty() {
            return Err("character_id 不能为空".to_string());
        }
        match preset_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(pid) => {
                validate_id(pid)?;
                if !self.index.items.iter().any(|i| i.id == pid) {
                    return Err(format!("预设不存在: {pid}"));
                }
                self.index
                    .character_bindings
                    .insert(cid.to_string(), pid.to_string());
            }
            None => {
                self.index.character_bindings.remove(cid);
            }
        }
        self.save_index()
    }

    /// 供引擎上下文热路径读取单卡专属预设：有绑定则覆盖当前请求快照，无绑定零开销返回。
    pub fn apply_character_binding(
        data_dir: &Path,
        character_id: &str,
        inject: &mut crate::services::prompt_inject_service::PromptInjectConfig,
    ) {
        let idx_path = data_dir.join("presets").join("index.json");
        if !idx_path.is_file() {
            return;
        }
        let svc = Self::new(data_dir);
        let Some(pid) = svc.bound_preset_id(character_id) else {
            return;
        };
        if let Ok(entry) = svc.get(pid) {
            inject.mode = crate::services::prompt_inject_service::InjectMode::StPreset;
            inject.st_preset = Some(entry.document);
            inject.active_preset_id = Some(entry.id);
        }
    }

    pub fn list(&self) -> Vec<PresetLibraryMeta> {
        self.index
            .items
            .iter()
            .map(|it| PresetLibraryMeta {
                id: it.id.clone(),
                name: it.name.clone(),
                updated_at: it.updated_at,
                prompt_count: it.prompt_count,
                has_sampling: it.has_sampling,
                is_active: self.index.active_id.as_deref() == Some(it.id.as_str()),
            })
            .collect()
    }

    pub fn get(&self, id: &str) -> Result<PresetLibraryEntry, String> {
        Self::read_entry(&self.presets_dir, id)
    }

    fn read_entry(presets_dir: &Path, id: &str) -> Result<PresetLibraryEntry, String> {
        validate_id(id)?;
        let path = presets_dir.join(format!("{id}.json"));
        let raw = std::fs::read_to_string(&path).map_err(|_| format!("预设不存在: {id}"))?;
        let mut entry: PresetLibraryEntry =
            serde_json::from_str(&raw).map_err(|e| format!("预设文件损坏: {e}"))?;
        ensure_pinned_identifiers(&mut entry.document);
        Ok(entry)
    }

    pub fn create(&mut self, mut document: StPresetDocument) -> Result<PresetLibraryEntry, String> {
        ensure_pinned_identifiers(&mut document);
        let id = format!("preset-{}", Uuid::new_v4().simple());
        let now = chrono::Utc::now().timestamp_millis();
        let name = if document.name.trim().is_empty() {
            "未命名预设".to_string()
        } else {
            document.name.trim().to_string()
        };
        document.name = name.clone();

        let entry = PresetLibraryEntry {
            id: id.clone(),
            name: name.clone(),
            updated_at: now,
            document,
        };
        self.write_entry(&entry)?;
        self.index.items.insert(
            0,
            PresetIndexItem {
                id,
                name,
                updated_at: now,
                prompt_count: entry.document.prompts.len(),
                has_sampling: entry.document.sampling.has_any(),
            },
        );
        self.save_index()?;
        Ok(entry)
    }

    // 与切换、绑定、编辑共用预设库锁，同组开关一次校验并原子替换条目。
    pub fn switch_prompts(
        &mut self,
        id: &str,
        patch: &PromptSwitches,
    ) -> Result<PresetLibraryEntry, String> {
        let effective = self
            .bound_preset_id(&patch.character_id)
            .or(self.active_id());
        if effective != Some(id) {
            return Err("当前使用的预设已切换".into());
        }
        let original = self.get(id)?;
        if original.updated_at != patch.updated_at || patch.changes.is_empty() {
            return Err("预设已更新或未指定开关".into());
        }
        let mut entry = original.clone();
        let doc = &mut entry.document;
        let mut seen = HashSet::new();
        for change in &patch.changes {
            let key = change.identifier.as_str();
            let mut rows = doc.prompt_order.iter_mut().filter(|r| r.identifier == key);
            let mut definitions = doc.prompts.iter_mut().filter(|p| p.identifier == key);
            let (Some(row), Some(prompt)) = (rows.next(), definitions.next()) else {
                return Err("未找到可切换的预设条目".into());
            };
            if key.is_empty()
                || !seen.insert(key)
                || rows.next().is_some()
                || definitions.next().is_some()
            {
                return Err("预设条目标识不唯一".into());
            }
            row.enabled = change.enabled;
            prompt.enabled = change.enabled;
        }
        let pos = self
            .index
            .items
            .iter()
            .position(|x| x.id == id)
            .ok_or("预设索引不存在")?;
        let old_time = self.index.items[pos].updated_at;
        entry.updated_at = chrono::Utc::now()
            .timestamp_millis()
            .max(original.updated_at.saturating_add(1));
        self.write_entry(&entry)?;
        self.index.items[pos].updated_at = entry.updated_at;
        if let Err(e) = self.save_index() {
            self.index.items[pos].updated_at = old_time;
            self.write_entry(&original)?;
            return Err(e);
        }
        Ok(entry)
    }

    pub fn update(
        &mut self,
        id: &str,
        name_opt: Option<String>,
        doc_opt: Option<StPresetDocument>,
    ) -> Result<PresetLibraryEntry, String> {
        let mut entry = self.get(id)?;
        if let Some(mut doc) = doc_opt {
            if doc.raw_extra.is_empty() && !entry.document.raw_extra.is_empty() {
                doc.raw_extra = entry.document.raw_extra.clone();
            }
            ensure_pinned_identifiers(&mut doc);
            entry.document = doc;
        }
        if let Some(new_name) = name_opt {
            let trimmed = new_name.trim();
            if !trimmed.is_empty() {
                entry.name = trimmed.to_string();
                entry.document.name = trimmed.to_string();
            }
        }
        entry.updated_at = chrono::Utc::now().timestamp_millis();
        self.write_entry(&entry)?;
        if let Some(meta) = self.index.items.iter_mut().find(|i| i.id == id) {
            meta.name = entry.name.clone();
            meta.updated_at = entry.updated_at;
            meta.prompt_count = entry.document.prompts.len();
            meta.has_sampling = entry.document.sampling.has_any();
        }
        self.save_index()?;
        Ok(entry)
    }

    pub fn set_active(&mut self, id: Option<String>) -> Result<(), String> {
        if let Some(ref target) = id {
            validate_id(target)?;
            if !self.index.items.iter().any(|i| i.id == *target) {
                return Err(format!("预设不存在: {target}"));
            }
        }
        let prior = (self.index.active_id.clone(), self.index.selection_explicit);
        self.index.active_id = id;
        self.index.selection_explicit = true;
        if let Err(err) = self.save_index() {
            (self.index.active_id, self.index.selection_explicit) = prior;
            return Err(err);
        }
        Ok(())
    }

    pub fn delete(&mut self, id: &str) -> Result<bool, String> {
        validate_id(id)?;
        let prior = self.index.clone();
        let before = self.index.items.len();
        self.index.items.retain(|i| i.id != id);
        if self.index.items.len() == before {
            return Ok(false);
        }
        if self.index.active_id.as_deref() == Some(id) {
            self.index.active_id = None;
            self.index.selection_explicit = true;
        }
        self.index.character_bindings.retain(|_, pid| pid != id);
        if let Err(err) = self.save_index() {
            self.index = prior;
            return Err(err);
        }
        let _ = std::fs::remove_file(self.preset_path(id));
        Ok(true)
    }

    // ===================== 会话级作者注 =====================

    pub fn get_author_note(&self, session_id: &str) -> AuthorNoteConfig {
        self.author_notes
            .get(session_id)
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_author_note(
        &mut self,
        session_id: &str,
        mut note: AuthorNoteConfig,
    ) -> Result<AuthorNoteConfig, String> {
        if session_id.trim().is_empty() {
            return Err("session_id 不能为空".to_string());
        }
        note.role = match note.role.as_str() {
            "user" => "user".to_string(),
            "assistant" => "assistant".to_string(),
            _ => "system".to_string(),
        };
        note.position = if note.position == "in_prompt" {
            "in_prompt".to_string()
        } else {
            "in_chat".to_string()
        };
        self.author_notes
            .insert(session_id.to_string(), note.clone());
        self.save_author_notes()?;
        Ok(note)
    }

    pub fn delete_author_note(&mut self, session_id: &str) {
        if self.author_notes.remove(session_id).is_some() {
            let _ = self.save_author_notes();
        }
    }

    fn preset_path(&self, id: &str) -> PathBuf {
        self.presets_dir.join(format!("{id}.json"))
    }

    fn write_entry(&self, entry: &PresetLibraryEntry) -> Result<(), String> {
        std::fs::create_dir_all(&self.presets_dir)
            .map_err(|e| format!("创建 presets 目录失败: {e}"))?;
        let data =
            serde_json::to_string_pretty(entry).map_err(|e| format!("序列化预设失败: {e}"))?;
        atomic_write(&self.preset_path(&entry.id), data.as_bytes())
            .map_err(|e| format!("写入预设文件失败: {e}"))
    }

    fn save_index(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.presets_dir)
            .map_err(|e| format!("创建 presets 目录失败: {e}"))?;
        let data = serde_json::to_string_pretty(&self.index)
            .map_err(|e| format!("序列化预设索引失败: {e}"))?;
        atomic_write(&self.presets_dir.join("index.json"), data.as_bytes())
            .map_err(|e| format!("写入预设索引失败: {e}"))
    }

    fn save_author_notes(&self) -> Result<(), String> {
        let data = serde_json::to_string_pretty(&self.author_notes)
            .map_err(|e| format!("序列化作者注失败: {e}"))?;
        atomic_write(&self.author_notes_path, data.as_bytes())
            .map_err(|e| format!("写入作者注失败: {e}"))
    }
}

fn validate_id(id: &str) -> Result<(), String> {
    if id.is_empty()
        || id.len() > 80
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("非法预设 ID".to_string());
    }
    Ok(())
}

fn load_index(dir: &Path) -> PresetIndexFile {
    let path = dir.join("index.json");
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn load_author_notes(path: &Path) -> HashMap<String, AuthorNoteConfig> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsing::st_preset::parse_st_preset_native;

    #[test]
    fn prompt_switches_only_update_existing_flags_for_current_binding() {
        use crate::parsing::st_preset::StPromptOrderEntry;
        let dir = std::env::temp_dir().join(format!("mori-switch-{}", Uuid::new_v4()));
        let mut lib = PresetLibraryService::new(&dir);
        let doc = parse_st_preset_native(r#"{
          "name":"同名","extensions":{"keep":42},"prompts":[
            {"identifier":"a","content":"甲"},{"identifier":"b","content":"乙"},{"identifier":"unused","content":"丙"}],
          "prompt_order":[{"character_id":100001,"order":[{"identifier":"b","enabled":false},{"identifier":"a","enabled":true}]}]
        }"#,None).unwrap();
        let global = lib.create(doc.clone()).unwrap();
        let card = lib.create(doc).unwrap();
        lib.set_active(Some(global.id.clone())).unwrap();
        lib.bind_character("one", Some(&card.id)).unwrap();
        let change = |key: &str, enabled| StPromptOrderEntry {
            identifier: key.into(),
            enabled,
        };
        let mut patch = PromptSwitches {
            character_id: "one".into(),
            updated_at: card.updated_at,
            changes: vec![change("a", false), change("b", true)],
        };
        assert!(lib.switch_prompts(&global.id, &patch).is_err());
        let mut expected = card.document.clone();
        for row in &mut expected.prompt_order {
            if row.identifier == "a" || row.identifier == "b" {
                row.enabled = row.identifier == "b";
            }
        }
        for row in &mut expected.prompts {
            if row.identifier == "a" || row.identifier == "b" {
                row.enabled = row.identifier == "b";
            }
        }
        let saved = lib.switch_prompts(&card.id, &patch).unwrap();
        assert_eq!(saved.document, expected);
        assert!(lib.switch_prompts(&card.id, &patch).is_err());
        patch.updated_at = saved.updated_at;
        patch.changes = vec![change("a", true), change("unused", true)];
        assert!(lib.switch_prompts(&card.id, &patch).is_err());
        patch.changes = vec![change("a", true), change("a", false)];
        assert!(lib.switch_prompts(&card.id, &patch).is_err());
        let reopened = PresetLibraryService::new(&dir);
        assert_eq!(reopened.get(&card.id).unwrap().document, expected);
        assert_eq!(reopened.get(&global.id).unwrap().document, global.document);
        assert_eq!(reopened.bound_preset_id("one"), Some(card.id.as_str()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn preset_library_crud_and_author_note_roundtrip() {
        let dir = std::env::temp_dir().join(format!("kedai-preset-lib-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let mut svc = PresetLibraryService::new(&dir);
        assert!(svc.list().is_empty());

        let doc = parse_st_preset_native(
            r#"{"name":"预设甲","temperature":0.9,"prompts":[{"identifier":"main","content":"hi"}]}"#,
            None,
        )
        .unwrap();
        let created = svc.create(doc).unwrap();
        assert_eq!(created.name, "预设甲");
        svc.set_active(Some(created.id.clone())).unwrap();
        assert_eq!(svc.active_id(), Some(created.id.as_str()));

        let renamed = svc
            .update(&created.id, Some("预设甲-改".into()), None)
            .unwrap();
        assert_eq!(renamed.name, "预设甲-改");

        // 会话作者注持久化往返
        let saved_an = svc
            .set_author_note(
                "sess-1",
                AuthorNoteConfig {
                    enabled: true,
                    content: "注意节奏".into(),
                    depth: 2,
                    role: "system".into(),
                    interval: 1,
                    position: "in_chat".into(),
                },
            )
            .unwrap();
        assert_eq!(saved_an.depth, 2);

        // 重载服务验证落盘持久化
        let reloaded = PresetLibraryService::new(&dir);
        assert_eq!(reloaded.list().len(), 1);
        assert_eq!(reloaded.list()[0].name, "预设甲-改");
        assert!(reloaded.list()[0].is_active);
        assert_eq!(reloaded.get_author_note("sess-1").content, "注意节奏");

        // 单卡专属预设绑定、覆盖快照与删除自动解绑
        svc.bind_character("char-1", Some(&created.id)).unwrap();
        assert_eq!(svc.bound_preset_id("char-1"), Some(created.id.as_str()));
        let mut snap = crate::services::prompt_inject_service::PromptInjectConfig::default();
        PresetLibraryService::apply_character_binding(&dir, "char-1", &mut snap);
        assert_eq!(snap.active_preset_id.as_deref(), Some(created.id.as_str()));
        assert_eq!(
            snap.st_preset.as_ref().map(|d| d.name.as_str()),
            Some("预设甲-改")
        );
        svc.delete(&created.id).unwrap();
        assert_eq!(svc.bound_preset_id("char-1"), None);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn update_preserves_existing_raw_extra_when_incoming_is_empty() {
        let dir = std::env::temp_dir().join(format!("kedai-preset-rawextra-{}", Uuid::new_v4()));
        let mut svc = PresetLibraryService::new(&dir);
        let raw = r#"{
            "name": "小猫之神",
            "prompts": [],
            "prompt_order": [],
            "extensions": {
                "regex_scripts": [{"id": "r1", "scriptName": "折叠", "findRegex": "a", "replaceString": "b", "disabled": false}]
            }
        }"#;
        let doc = crate::parsing::st_preset::parse_st_preset_native(raw, None).unwrap();
        let created = svc.create(doc).unwrap();
        assert_eq!(created.document.extract_regex_scripts().len(), 1);

        let mut stripped = created.document.clone();
        stripped.raw_extra.clear();
        let updated = svc
            .update(&created.id, Some("小猫之神-改".into()), Some(stripped))
            .unwrap();
        assert_eq!(updated.document.extract_regex_scripts().len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
