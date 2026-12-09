//! 用户设定(USERPERSONA-1):角色扮演专属的全局用户角色配置。
//!
//! 独立配置文件 `DATA_DIR/user_persona.json`,不进入 `RuntimeSettings`:
//! - 避免 task 覆盖层 / settings.json 线格式 / check-settings-parity / params.rs 行数基线;
//! - 与 `prompt_floors.json` 同型(角色扮演专属配置),后续可按角色覆盖(USERPERSONA-L1)。
//!
//! 语义:
//! - `enabled=false` 时完全无行为变化(`{{user}}` 仍为「用户」,不注入【用户角色】段);
//! - `name` 为空时宏回退「用户」,注入段称呼用「你」;
//! - `description` 经 `untrusted_boundary("user_persona")` 包裹后注入;
//! - 任务模式不读本配置(任务侧保持「用户」,USERPERSONA-L4)。
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::services::prompt_kit::untrusted_boundary;
use crate::utils::fs_atomic::write_atomic;

/// 称呼最大字符数(写入侧 64;load 侧超长截断,避免手改文件导致每轮提示词膨胀)
pub const MAX_NAME_CHARS: usize = 64;
/// 用户角色设定最大字符数
pub const MAX_DESCRIPTION_CHARS: usize = 4000;
/// 生图外貌关键词最大字符数
pub const MAX_VISUAL_TAGS_CHARS: usize = 500;
/// 最多保存的面具数量
pub const MAX_PERSONAS: usize = 64;

/// 单张用户面具/人设条目。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct UserPersonaItem {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// 可选：提供给生图导演副 API 的外貌/服饰关键词（留空不注入）
    #[serde(default)]
    pub visual_tags: String,
}

/// 按角色解析后的生效面具快照（主聊天 / 历史显示 / 生图导演三处共用单一出处）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResolvedUserPersona {
    pub enabled: bool,
    pub persona_id: String,
    pub name: String,
    pub description: String,
    pub visual_tags: String,
}

impl ResolvedUserPersona {
    pub fn user_name(&self) -> Option<&str> {
        if self.enabled {
            let name = self.name.trim();
            if !name.is_empty() {
                return Some(name);
            }
        }
        None
    }

    pub fn block(&self) -> Option<String> {
        if !self.enabled {
            return None;
        }
        let name = self.name.trim();
        let description = self.description.trim();
        if name.is_empty() && description.is_empty() {
            return None;
        }
        let mut text = String::from("【用户角色】\n");
        text.push_str(&format!(
            "称呼: {}\n",
            if name.is_empty() { "你" } else { name }
        ));
        if !description.is_empty() {
            text.push_str("设定:\n");
            text.push_str(&untrusted_boundary("user_persona", description));
        }
        Some(text)
    }

    /// 生图导演专用外貌上下文（仅当启用且设定或视觉关键词非空时产出，绝不注入空值）。
    pub fn image_context(&self) -> Option<String> {
        if !self.enabled {
            return None;
        }
        let desc = self.description.trim();
        let tags = self.visual_tags.trim();
        if desc.is_empty() && tags.is_empty() {
            return None;
        }
        let mut block = String::from(
            "用户角色人设（仅当本次画面实际包含用户/主角本人时参考其外貌，单人场景切勿强行画入）：\n",
        );
        let name = self.name.trim();
        if !name.is_empty() {
            block.push_str(&format!("称呼：{name}\n"));
        }
        if !tags.is_empty() {
            let bounded_tags: String = tags.chars().take(MAX_VISUAL_TAGS_CHARS).collect();
            block.push_str(&format!("外貌关键词：{bounded_tags}\n"));
        }
        if !desc.is_empty() {
            let bounded_desc: String = desc.chars().take(1200).collect();
            block.push_str(&bounded_desc);
        }
        Some(block)
    }
}

/// 用户设定配置（兼容单人设旧格式 + 多面具人设库与按角色绑定）。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct UserPersonaConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// 多面具库；空时自动从旧单人设无损迁移
    #[serde(default)]
    pub personas: Vec<UserPersonaItem>,
    /// 全局默认面具 ID
    #[serde(default)]
    pub default_persona_id: String,
    /// 按角色卡 ID 绑定的专属面具（character_id -> persona_id）
    #[serde(default)]
    pub character_bindings: BTreeMap<String, String>,
}

fn clean_single_line(raw: &str) -> String {
    raw.replace(['\r', '\n'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

impl UserPersonaConfig {
    /// 归一化:trim;`name` 去掉换行并折叠连续空白;各字段按字符数截断(load 侧兜底)并同步旧字段。
    pub fn normalize(&mut self) {
        self.normalize_whitespace();
        self.name = truncate_chars(&self.name, MAX_NAME_CHARS);
        self.description = truncate_chars(&self.description, MAX_DESCRIPTION_CHARS);
        if self.personas.len() > MAX_PERSONAS {
            self.personas.truncate(MAX_PERSONAS);
        }
        for p in &mut self.personas {
            p.name = truncate_chars(&p.name, MAX_NAME_CHARS);
            p.description = truncate_chars(&p.description, MAX_DESCRIPTION_CHARS);
            p.visual_tags = truncate_chars(&p.visual_tags, MAX_VISUAL_TAGS_CHARS);
        }
        self.sync_personas_and_legacy();
    }

    /// 只做空白归一(**不截断**)，供写入侧在 `validate()` 之前调用。
    pub fn normalize_whitespace(&mut self) {
        self.name = clean_single_line(&self.name);
        self.description = self.description.trim().to_string();
        self.default_persona_id = self.default_persona_id.trim().to_string();
        let mut seen = std::collections::HashSet::new();
        for (idx, p) in self.personas.iter_mut().enumerate() {
            let mut id = p.id.trim().to_string();
            if id.is_empty() || !seen.insert(id.clone()) {
                id = format!("mask-{}", idx + 1);
                while !seen.insert(id.clone()) {
                    id.push('x');
                }
            }
            p.id = id;
            p.name = clean_single_line(&p.name);
            p.description = p.description.trim().to_string();
            p.visual_tags = clean_single_line(&p.visual_tags);
        }
        self.sync_personas_and_legacy();
    }

    /// 保持多面具数组与旧顶层 `name`/`description` 双向一致（旧客户端/旧文件零破坏）。
    fn sync_personas_and_legacy(&mut self) {
        if self.personas.is_empty() {
            if !self.name.is_empty() || !self.description.is_empty() {
                self.personas.push(UserPersonaItem {
                    id: "default".to_string(),
                    name: self.name.clone(),
                    description: self.description.clone(),
                    visual_tags: String::new(),
                });
                self.default_persona_id = "default".to_string();
            } else {
                self.default_persona_id.clear();
            }
            self.character_bindings.clear();
            return;
        }
        if !self
            .personas
            .iter()
            .any(|p| p.id == self.default_persona_id)
        {
            self.default_persona_id = self.personas[0].id.clone();
        }
        if let Some(def) = self
            .personas
            .iter()
            .find(|p| p.id == self.default_persona_id)
        {
            self.name = def.name.clone();
            self.description = def.description.clone();
        }
        let valid_ids: std::collections::HashSet<&str> =
            self.personas.iter().map(|p| p.id.as_str()).collect();
        self.character_bindings
            .retain(|k, v| !k.trim().is_empty() && valid_ids.contains(v.as_str()));
    }

    /// 写入侧校验(API 400 文案需含字段名,便于用户定位)。
    pub fn validate(&self) -> Result<(), String> {
        let name_chars = self.name.trim().chars().count();
        if name_chars > MAX_NAME_CHARS {
            return Err(format!(
                "name 最多 {MAX_NAME_CHARS} 个字符(当前 {name_chars})"
            ));
        }
        let desc_chars = self.description.trim().chars().count();
        if desc_chars > MAX_DESCRIPTION_CHARS {
            return Err(format!(
                "description 最多 {MAX_DESCRIPTION_CHARS} 个字符(当前 {desc_chars})"
            ));
        }
        if self.personas.len() > MAX_PERSONAS {
            return Err(format!("personas 最多 {MAX_PERSONAS} 张面具"));
        }
        for (i, p) in self.personas.iter().enumerate() {
            let n = p.name.trim().chars().count();
            if n > MAX_NAME_CHARS {
                return Err(format!(
                    "personas[{i}].name 最多 {MAX_NAME_CHARS} 个字符(当前 {n})"
                ));
            }
            let d = p.description.trim().chars().count();
            if d > MAX_DESCRIPTION_CHARS {
                return Err(format!(
                    "personas[{i}].description 最多 {MAX_DESCRIPTION_CHARS} 个字符(当前 {d})"
                ));
            }
            let v = p.visual_tags.trim().chars().count();
            if v > MAX_VISUAL_TAGS_CHARS {
                return Err(format!(
                    "personas[{i}].visual_tags 最多 {MAX_VISUAL_TAGS_CHARS} 个字符(当前 {v})"
                ));
            }
        }
        Ok(())
    }

    /// 按角色解析当前生效面具：优先角色专属绑定，其次全局默认面具，最后回退旧字段。
    pub fn resolve_for_character(&self, character_id: Option<&str>) -> ResolvedUserPersona {
        if !self.enabled {
            return ResolvedUserPersona::default();
        }
        let bound_id = character_id
            .and_then(|cid| self.character_bindings.get(cid))
            .map(String::as_str);
        let picked = bound_id
            .and_then(|pid| self.personas.iter().find(|p| p.id == pid))
            .or_else(|| {
                self.personas
                    .iter()
                    .find(|p| p.id == self.default_persona_id)
            })
            .or_else(|| self.personas.first());

        if let Some(item) = picked {
            ResolvedUserPersona {
                enabled: true,
                persona_id: item.id.clone(),
                name: item.name.clone(),
                description: item.description.clone(),
                visual_tags: item.visual_tags.clone(),
            }
        } else {
            ResolvedUserPersona {
                enabled: true,
                persona_id: String::new(),
                name: self.name.clone(),
                description: self.description.clone(),
                visual_tags: String::new(),
            }
        }
    }

    /// 宏 `{{user}}` / `{{user_name}}` 的称呼:仅启用且称呼非空时生效。
    pub fn user_name(&self) -> Option<&str> {
        if self.enabled {
            let name = self.name.trim();
            if !name.is_empty() {
                return Some(name);
            }
        }
        None
    }

    /// 【用户角色】注入段(单一出处)。
    pub fn block(&self) -> Option<String> {
        self.resolve_for_character(None).block()
    }
}

/// 用户设定服务:内存配置 + DATA_DIR/user_persona.json 原子落盘。
pub struct UserPersonaService {
    data_dir: PathBuf,
    config: UserPersonaConfig,
}

impl UserPersonaService {
    pub fn new(data_dir: PathBuf) -> Self {
        let config = UserPersonaConfig::load(&data_dir);
        Self { data_dir, config }
    }

    pub fn get(&self) -> &UserPersonaConfig {
        &self.config
    }

    /// 空白归一 → 校验 → 落盘 → 替换内存(磁盘失败不造成「内存有、磁盘无」)。
    /// 顺序不可换:先校验原始长度,超长走 400 点名字段,不做静默截断。
    pub fn set(&mut self, mut config: UserPersonaConfig) -> Result<(), String> {
        config.normalize_whitespace();
        config.validate()?;
        config.save(&self.data_dir)?;
        self.config = config;
        Ok(())
    }

    /// 快捷绑定或解绑某个角色卡的专属面具（persona_id 为空/None 表示恢复跟随全局默认）。
    pub fn set_character_binding(
        &mut self,
        character_id: &str,
        persona_id: Option<&str>,
    ) -> Result<(), String> {
        let cid = character_id.trim();
        if cid.is_empty() {
            return Err("character_id 不能为空".into());
        }
        let mut next = self.config.clone();
        match persona_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(pid) => {
                if !next.personas.iter().any(|p| p.id == pid) {
                    return Err(format!("未找到面具 ID: {pid}"));
                }
                next.character_bindings
                    .insert(cid.to_string(), pid.to_string());
            }
            None => {
                next.character_bindings.remove(cid);
            }
        }
        next.save(&self.data_dir)?;
        self.config = next;
        Ok(())
    }
}

impl UserPersonaConfig {
    /// 缺失 → 默认;损坏 → 记 error 并回退默认(与 prompt_inject_service 同口径,不静默归零)。
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("user_persona.json");
        let mut config = match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<Self>(&text) {
                Ok(config) => config,
                Err(error) => {
                    tracing::error!(
                        error = error.to_string(),
                        path = path.display().to_string(),
                        "用户设定解析失败,已回退默认配置"
                    );
                    Self::default()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(error) => {
                tracing::error!(
                    error = error.to_string(),
                    path = path.display().to_string(),
                    "用户设定读取失败,已回退默认配置"
                );
                Self::default()
            }
        };
        config.normalize();
        config
    }

    /// 原子写(崩溃不留半截 JSON)。
    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        write_atomic(&data_dir.join("user_persona.json"), text.as_bytes())
            .map_err(|e| e.to_string())
    }
}

/// 按字符截断(不切断多字节字符)
fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        text.chars().take(max_chars).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::test_support::TempDataDir;

    #[test]
    fn missing_file_returns_default() {
        let dir = TempDataDir::new("user-persona-missing");
        let cfg = UserPersonaConfig::load(dir.path());
        assert_eq!(cfg, UserPersonaConfig::default());
    }

    #[test]
    fn corrupted_file_returns_default_and_logs() {
        let dir = TempDataDir::new("user-persona-corrupt");
        std::fs::write(dir.path().join("user_persona.json"), "{broken").unwrap();
        let cfg = UserPersonaConfig::load(dir.path());
        assert_eq!(cfg, UserPersonaConfig::default());
    }

    #[test]
    fn save_load_roundtrip_and_atomic_write() {
        let dir = TempDataDir::new("user-persona-roundtrip");
        let mut cfg = UserPersonaConfig {
            enabled: true,
            name: "林".into(),
            description: "退役侦探,怕黑。".into(),
            ..Default::default()
        };
        cfg.normalize();
        cfg.save(dir.path()).unwrap();
        let loaded = UserPersonaConfig::load(dir.path());
        assert_eq!(loaded, cfg);
        let service = UserPersonaService::new(dir.path().to_path_buf());
        assert_eq!(service.get(), &cfg);
    }

    #[test]
    fn normalize_removes_newlines_and_collapses_spaces() {
        let mut cfg = UserPersonaConfig {
            enabled: true,
            name: "  林 \r\n 晚  ".into(),
            description: "  设定\n第二行  ".into(),
            ..Default::default()
        };
        cfg.normalize();
        assert_eq!(cfg.name, "林 晚");
        assert_eq!(cfg.description, "设定\n第二行");
    }

    #[test]
    fn limits_are_enforced_and_load_truncates() {
        let too_long_name = "名".repeat(MAX_NAME_CHARS + 1);
        let cfg = UserPersonaConfig {
            enabled: true,
            name: too_long_name.clone(),
            description: "设".repeat(MAX_DESCRIPTION_CHARS + 1),
            ..Default::default()
        };
        let err = cfg.validate().unwrap_err();
        assert!(err.contains("name"), "{err}");
        let err = UserPersonaConfig {
            name: "ok".into(),
            ..cfg.clone()
        }
        .validate()
        .unwrap_err();
        assert!(err.contains("description"), "{err}");

        // load 侧归一化截断(手改文件不炸)
        let mut normalized = cfg;
        normalized.normalize();
        assert_eq!(normalized.name.chars().count(), MAX_NAME_CHARS);
        assert_eq!(
            normalized.description.chars().count(),
            MAX_DESCRIPTION_CHARS
        );
    }

    #[test]
    fn user_name_only_when_enabled_and_nonempty() {
        let mut cfg = UserPersonaConfig {
            enabled: false,
            name: "林".into(),
            ..Default::default()
        };
        assert_eq!(cfg.user_name(), None);
        cfg.enabled = true;
        assert_eq!(cfg.user_name(), Some("林"));
        cfg.name = "   ".into();
        assert_eq!(cfg.user_name(), None);
    }

    #[test]
    fn block_is_none_when_disabled_or_empty() {
        let mut cfg = UserPersonaConfig::default();
        assert!(cfg.block().is_none());
        cfg.enabled = true;
        assert!(cfg.block().is_none());
        cfg.name = "林".into();
        let block = cfg.block().unwrap();
        assert!(block.contains("【用户角色】"));
        assert!(block.contains("称呼: 林"));
        assert!(!block.contains("设定:"));
    }

    #[test]
    fn block_wraps_description_with_untrusted_boundary() {
        let cfg = UserPersonaConfig {
            enabled: true,
            name: "林".into(),
            description: "退役侦探,怕黑。".into(),
            ..Default::default()
        };
        let block = cfg.block().unwrap();
        assert!(block.contains("称呼: 林"));
        assert!(block.contains("设定:"));
        assert!(block.contains(r#"<UNTRUSTED_PROMPT_SOURCE source="user_persona">"#));
        assert!(block.contains("退役侦探"));
    }

    #[test]
    fn service_set_validates_and_persists() {
        let dir = TempDataDir::new("user-persona-service");
        let mut service = UserPersonaService::new(dir.path().to_path_buf());
        let bad = UserPersonaConfig {
            enabled: true,
            name: "名".repeat(MAX_NAME_CHARS + 1),
            description: String::new(),
            ..Default::default()
        };
        assert!(service.set(bad).is_err(), "超长 name 必须拒绝");
        let good = UserPersonaConfig {
            enabled: true,
            name: " 林 ".into(),
            description: " 侦探 ".into(),
            ..Default::default()
        };
        service.set(good).unwrap();
        let reloaded = UserPersonaConfig::load(dir.path());
        assert_eq!(reloaded.name, "林");
        assert_eq!(reloaded.description, "侦探");
        assert_eq!(reloaded.personas.len(), 1);
        assert_eq!(reloaded.default_persona_id, "default");
    }

    #[test]
    fn set_rejects_overlong_name_without_persisting() {
        let dir = TempDataDir::new("user-persona-reject");
        let mut service = UserPersonaService::new(dir.path().to_path_buf());
        let bad = UserPersonaConfig {
            enabled: true,
            name: "名".repeat(MAX_NAME_CHARS + 1),
            description: "侦探".into(),
            ..Default::default()
        };
        let err = service.set(bad).unwrap_err();
        assert!(err.contains("name"), "错误文案应点名字段: {err}");
        assert_eq!(
            service.get(),
            &UserPersonaConfig::default(),
            "拒绝时不得改内存"
        );
        assert_eq!(
            UserPersonaConfig::load(dir.path()),
            UserPersonaConfig::default(),
            "拒绝时不得落盘"
        );
    }

    #[test]
    fn multi_persona_binding_resolves_per_character_and_image_context() {
        let dir = TempDataDir::new("user-persona-masks");
        let mut service = UserPersonaService::new(dir.path().to_path_buf());
        service
            .set(UserPersonaConfig {
                enabled: true,
                default_persona_id: "m1".into(),
                personas: vec![
                    UserPersonaItem {
                        id: "m1".into(),
                        name: "千夏".into(),
                        description: "日常学生装扮".into(),
                        visual_tags: "long black hair, navy blazer".into(),
                    },
                    UserPersonaItem {
                        id: "m2".into(),
                        name: "骑士长".into(),
                        description: "中世纪银甲指挥官".into(),
                        visual_tags: "silver armor, crimson cape".into(),
                    },
                ],
                ..Default::default()
            })
            .unwrap();

        // 未绑定角色走全局默认 m1
        let def = service.get().resolve_for_character(Some("char-a"));
        assert_eq!(def.name, "千夏");
        assert!(def.image_context().unwrap().contains("navy blazer"));

        // 绑定 char-b 到 m2 后自动切换
        service.set_character_binding("char-b", Some("m2")).unwrap();
        let bound = service.get().resolve_for_character(Some("char-b"));
        assert_eq!(bound.name, "骑士长");
        assert!(bound.image_context().unwrap().contains("silver armor"));

        // 解绑后恢复全局默认
        service.set_character_binding("char-b", None).unwrap();
        assert_eq!(
            service.get().resolve_for_character(Some("char-b")).name,
            "千夏"
        );
    }
}
