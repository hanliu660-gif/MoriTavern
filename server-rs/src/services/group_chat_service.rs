//! 多角色群聊服务（Phase 4.1）：
//!
//! 持久化至 `DATA_DIR/group_chats.json`（按 `session_id` 索引，单人会话零开销、零侵入）。
//! 支持三种发言策略：
//! - `natural`：优先响应用户在最新消息中点名的角色，否则自动轮换避免同一角色连发；
//! - `round_robin`：按成员列表顺序轮流发言（自动跳过已临时禁言/离场的角色）；
//! - `manual`：严格按玩家点将的 `next_speaker_id` 发言。

use crate::models::types::CharacterRecord;
use crate::utils::fs_atomic::write_atomic;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const GROUP_CHATS_FILE: &str = "group_chats.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupChatConfig {
    pub session_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub member_ids: Vec<String>,
    #[serde(default = "default_strategy")]
    pub strategy: String,
    #[serde(default)]
    pub next_speaker_id: Option<String>,
    #[serde(default)]
    pub last_speaker_id: Option<String>,
    #[serde(default)]
    pub muted_ids: Vec<String>,
    #[serde(default)]
    pub updated_at: String,
}

fn default_strategy() -> String {
    "natural".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupMemberView {
    pub id: String,
    pub name: String,
    pub chara_name: String,
    pub avatar_file: Option<String>,
    pub muted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupSpeakerChoice {
    pub character_id: String,
    pub name: String,
    pub avatar_file: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct GroupChatStore {
    #[serde(default)]
    groups: BTreeMap<String, GroupChatConfig>,
}

pub struct GroupChatService {
    data_dir: PathBuf,
    store: GroupChatStore,
}

pub fn avatar_basename(avatar_path: Option<&str>) -> Option<String> {
    avatar_path.and_then(|p| {
        p.rsplit(['/', '\\'])
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    })
}

fn normalize_strategy(raw: &str) -> String {
    match raw.trim() {
        "round_robin" => "round_robin".to_string(),
        "manual" => "manual".to_string(),
        _ => "natural".to_string(),
    }
}

impl GroupChatService {
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join(GROUP_CHATS_FILE);
        let store = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str::<GroupChatStore>(&t).ok())
            .unwrap_or_default();
        Self {
            data_dir: data_dir.to_path_buf(),
            store,
        }
    }

    fn save(&self) -> Result<(), String> {
        let text = serde_json::to_string_pretty(&self.store).map_err(|e| e.to_string())?;
        write_atomic(&self.data_dir.join(GROUP_CHATS_FILE), text.as_bytes())
            .map_err(|e| format!("保存群聊配置失败: {e}"))
    }

    pub fn list(&self) -> Vec<GroupChatConfig> {
        let mut out: Vec<_> = self.store.groups.values().cloned().collect();
        out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        out
    }

    pub fn get(&self, session_id: &str) -> Option<GroupChatConfig> {
        self.store.groups.get(session_id).cloned()
    }

    pub fn upsert(&mut self, mut cfg: GroupChatConfig) -> Result<GroupChatConfig, String> {
        cfg.session_id = cfg.session_id.trim().to_string();
        if cfg.session_id.is_empty() {
            return Err("缺少 session_id".into());
        }
        let mut dedup = Vec::new();
        for id in cfg.member_ids {
            let clean = id.trim().to_string();
            if !clean.is_empty() && !dedup.contains(&clean) {
                dedup.push(clean);
            }
        }
        if dedup.len() < 2 {
            return Err("多角色群聊至少需要选择 2 位角色".into());
        }
        cfg.member_ids = dedup;
        cfg.muted_ids.retain(|id| cfg.member_ids.contains(id));
        cfg.strategy = normalize_strategy(&cfg.strategy);
        if let Some(ref next_id) = cfg.next_speaker_id {
            if !cfg.member_ids.contains(next_id) {
                cfg.next_speaker_id = None;
            }
        }
        if cfg.name.trim().is_empty() {
            cfg.name = "多角色群聊".to_string();
        } else {
            cfg.name = cfg.name.trim().chars().take(48).collect();
        }
        cfg.updated_at = chrono::Utc::now().to_rfc3339();
        self.store.groups.insert(cfg.session_id.clone(), cfg.clone());
        self.save()?;
        Ok(cfg)
    }

    pub fn set_next_speaker(
        &mut self,
        session_id: &str,
        speaker_id: Option<String>,
    ) -> Result<GroupChatConfig, String> {
        let Some(cfg) = self.store.groups.get_mut(session_id) else {
            return Err("当前会话不是群聊".into());
        };
        cfg.next_speaker_id = speaker_id.filter(|id| cfg.member_ids.contains(id));
        cfg.updated_at = chrono::Utc::now().to_rfc3339();
        let cloned = cfg.clone();
        self.save()?;
        Ok(cloned)
    }

    pub fn record_spoken(&mut self, session_id: &str, speaker_id: &str) {
        if let Some(cfg) = self.store.groups.get_mut(session_id) {
            cfg.last_speaker_id = Some(speaker_id.to_string());
            if cfg.strategy != "manual" {
                cfg.next_speaker_id = None;
            }
            cfg.updated_at = chrono::Utc::now().to_rfc3339();
            let _ = self.save();
        }
    }

    pub fn remove(&mut self, session_id: &str) -> Result<bool, String> {
        let existed = self.store.groups.remove(session_id).is_some();
        if existed {
            self.save()?;
        }
        Ok(existed)
    }
}

/// 根据群聊配置与玩家最新输入挑选本轮发言角色。
pub fn pick_group_speaker(
    cfg: &GroupChatConfig,
    user_text: &str,
    members: &[CharacterRecord],
) -> Option<GroupSpeakerChoice> {
    if members.is_empty() {
        return None;
    }
    let active: Vec<&CharacterRecord> = members
        .iter()
        .filter(|c| !cfg.muted_ids.iter().any(|m| m == &c.id))
        .collect();
    let pool = if active.is_empty() {
        members.iter().collect::<Vec<_>>()
    } else {
        active
    };

    // 1. 显式点将优先（玩家点击头像条指定下一位发言人）
    if let Some(ref forced_id) = cfg.next_speaker_id {
        if let Some(ch) = pool.iter().find(|c| &c.id == forced_id) {
            return Some(to_choice(ch));
        }
    }

    // 2. 轮流发言（round_robin）
    if cfg.strategy == "round_robin" {
        if let Some(ref last_id) = cfg.last_speaker_id {
            if let Some(pos) = pool.iter().position(|c| &c.id == last_id) {
                let next = pool[(pos + 1) % pool.len()];
                return Some(to_choice(next));
            }
        }
        return Some(to_choice(pool[0]));
    }

    // 3. 自然接话（natural）：先匹配用户话里点名的角色，再避开上一轮刚说过话的角色
    let trimmed = user_text.trim();
    if !trimmed.is_empty() {
        let lower = trimmed.to_lowercase();
        for ch in &pool {
            let cn = ch.chara_name.trim().to_lowercase();
            let nm = ch.name.trim().to_lowercase();
            if (!cn.is_empty() && lower.contains(&cn)) || (!nm.is_empty() && lower.contains(&nm)) {
                return Some(to_choice(ch));
            }
        }
    }
    if let Some(ref last_id) = cfg.last_speaker_id {
        if let Some(pos) = pool.iter().position(|c| &c.id == last_id) {
            let next = pool[(pos + 1) % pool.len()];
            return Some(to_choice(next));
        }
    }
    Some(to_choice(pool[0]))
}

fn to_choice(ch: &CharacterRecord) -> GroupSpeakerChoice {
    GroupSpeakerChoice {
        character_id: ch.id.clone(),
        name: if ch.chara_name.trim().is_empty() {
            ch.name.clone()
        } else {
            ch.chara_name.clone()
        },
        avatar_file: avatar_basename(ch.avatar_path.as_deref()),
    }
}

fn excerpt(s: &str, max_chars: usize) -> String {
    let compact: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.chars().count() <= max_chars {
        compact
    } else {
        let head: String = compact.chars().take(max_chars).collect();
        format!("{head}…")
    }
}

/// 组装多角色群聊系统提示段（仅群聊会话注入；单人会话永不触发）。
pub fn build_group_context_block(
    cfg: &GroupChatConfig,
    speaker: &GroupSpeakerChoice,
    members: &[CharacterRecord],
    user_name: &str,
) -> String {
    let mut lines = Vec::new();
    lines.push(format!("【多角色群聊场景：{}】", cfg.name));
    lines.push("在场角色设定概览：".to_string());
    for ch in members {
        let cname = if ch.chara_name.trim().is_empty() {
            ch.name.as_str()
        } else {
            ch.chara_name.as_str()
        };
        let muted_tag = if cfg.muted_ids.iter().any(|m| m == &ch.id) {
            "（当前暂离/旁听）"
        } else {
            ""
        };
        let desc = excerpt(&ch.description, 220);
        if desc.is_empty() {
            lines.push(format!("- {cname}{muted_tag}"));
        } else {
            lines.push(format!("- {cname}{muted_tag}：{desc}"));
        }
    }
    lines.push(format!(
        "【本轮发言指令】现在轮到「{}」发言。请完全以「{}」的性格、口吻与视角回应当前剧情，自然与「{}」及其他在场角色互动；不要替其他群成员或「{}」代写长段台词与动作，也不要在正文开头自己重复写「[{}]:」前缀。",
        speaker.name, speaker.name, user_name, user_name, speaker.name
    ));
    lines.join("\n")
}

/// 若消息属于群聊助手回复，为送入 LLM 的历史正文补上 `[发言角色名]: ` 前缀，防止模型串角。
pub fn format_group_history_content(extra: &serde_json::Value, content: &str) -> String {
    let Some(speaker) = extra
        .get("speaker_name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return content.to_string();
    };
    let prefix = format!("[{speaker}]:");
    if content.trim_start().starts_with(&prefix) {
        content.to_string()
    } else {
        format!("{prefix} {content}")
    }
}

/// 静态读取单会话群聊配置（供引擎热路径免锁读取，仅当 `group_chats.json` 存在时触盘）。
pub fn load_group_for_session(data_dir: &Path, session_id: &str) -> Option<GroupChatConfig> {
    let path = data_dir.join(GROUP_CHATS_FILE);
    if !path.is_file() {
        return None;
    }
    GroupChatService::load(data_dir).get(session_id)
}

fn active_speakers_map() -> &'static std::sync::Mutex<std::collections::HashMap<String, GroupSpeakerChoice>> {
    static MAP: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, GroupSpeakerChoice>>> =
        std::sync::OnceLock::new();
    MAP.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

pub fn set_active_speaker(session_id: &str, speaker: GroupSpeakerChoice) {
    if let Ok(mut g) = active_speakers_map().lock() {
        g.insert(session_id.to_string(), speaker);
    }
}

pub fn take_active_speaker(session_id: &str) -> Option<GroupSpeakerChoice> {
    active_speakers_map()
        .lock()
        .ok()
        .and_then(|mut g| g.remove(session_id))
}

/// Phase 4 引擎上下文统一挂点（群聊发言人选择 + 历史署名防串角 + 朋友圈轻量回灌）：
/// 仅在群聊会话或用户主动开启朋友圈回灌时返回额外提示段；单人常规会话零开销返回原值。
pub fn enrich_phase4_prompt_block(
    data_dir: &Path,
    session_id: &str,
    user_input: &str,
    user_name: &str,
    characters: &crate::services::character_service::CharacterService,
    history: &[crate::models::types::MessageRecord],
    tuples: &mut [(String, String)],
    base_block: Option<String>,
) -> Option<String> {
    let mut parts: Vec<String> = base_block.into_iter().collect();

    if let Some(cfg) = load_group_for_session(data_dir, session_id) {
        let members: Vec<CharacterRecord> = cfg
            .member_ids
            .iter()
            .filter_map(|id| characters.get(id))
            .collect();
        if let Some(speaker) = pick_group_speaker(&cfg, user_input, &members) {
            set_active_speaker(session_id, speaker.clone());
            parts.push(build_group_context_block(&cfg, &speaker, &members, user_name));
        }
        // 为历史助手消息补 `[发言人]: ` 前缀，防止多角色串角
        let tail_start = history.len().saturating_sub(tuples.len());
        for (i, (role, content)) in tuples.iter_mut().enumerate() {
            if role == "assistant" {
                if let Some(rec) = history.get(tail_start + i) {
                    *content = format_group_history_content(&rec.extra, content);
                }
            }
        }
    }

    if let Some(moments) =
        crate::services::phone_sim_service::build_moments_injection_block(data_dir, session_id)
    {
        parts.push(moments);
    }

    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n\n"))
    }
}

/// 在助手消息落库前写入本轮群聊发言人元数据，并推进 `last_speaker_id`。
pub fn stamp_group_speaker_on_finish(
    data_dir: &Path,
    session_id: &str,
    extra: &mut serde_json::Value,
) {
    let Some(speaker) = take_active_speaker(session_id) else {
        return;
    };
    if let Some(obj) = extra.as_object_mut() {
        obj.insert(
            "speaker_character_id".to_string(),
            serde_json::Value::String(speaker.character_id.clone()),
        );
        obj.insert(
            "speaker_name".to_string(),
            serde_json::Value::String(speaker.name.clone()),
        );
        if let Some(av) = &speaker.avatar_file {
            obj.insert("speaker_avatar".to_string(), serde_json::Value::String(av.clone()));
        }
    }
    let mut svc = GroupChatService::load(data_dir);
    svc.record_spoken(session_id, &speaker.character_id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::test_support::TempDataDir;

    fn sample_char(id: &str, name: &str, desc: &str) -> CharacterRecord {
        CharacterRecord {
            id: id.into(),
            name: name.into(),
            chara_name: name.into(),
            description: desc.into(),
            file_path: String::new(),
            avatar_path: Some(format!("/avatars/{id}.png")),
            data_raw: None,
            first_mes: None,
            alternate_greetings: None,
            regex_scripts: None,
            card_plugins: None,
            creator: None,
            character_version: None,
            creator_notes: None,
            created_at: String::new(),
        }
    }

    #[test]
    fn picks_mentioned_character_in_natural_and_rotates_in_round_robin() {
        let members = vec![
            sample_char("c1", "矢车菊", "温柔学妹"),
            sample_char("c2", "苏天晴", "元气青梅"),
            sample_char("c3", "白露", "冷静学姐"),
        ];
        let mut cfg = GroupChatConfig {
            session_id: "s1".into(),
            name: "茶话会".into(),
            member_ids: vec!["c1".into(), "c2".into(), "c3".into()],
            strategy: "natural".into(),
            next_speaker_id: None,
            last_speaker_id: Some("c1".into()),
            muted_ids: vec!["c2".into()],
            updated_at: String::new(),
        };

        // c2 被禁言时，natural 避开 c1 选到 c3
        let chosen = pick_group_speaker(&cfg, "大家好呀", &members).unwrap();
        assert_eq!(chosen.character_id, "c3");

        // 解除禁言并点名苏天晴，优先命中 c2
        cfg.muted_ids.clear();
        let mentioned = pick_group_speaker(&cfg, "天晴，帮我拿一下杯子", &members).unwrap();
        assert_eq!(mentioned.character_id, "c2");

        // round_robin 紧接 last_speaker_id(c1) 轮到 c2
        cfg.strategy = "round_robin".into();
        let rr = pick_group_speaker(&cfg, "随便聊聊", &members).unwrap();
        assert_eq!(rr.character_id, "c2");

        // 显式点将覆盖一切策略
        cfg.next_speaker_id = Some("c3".into());
        let forced = pick_group_speaker(&cfg, "天晴在吗", &members).unwrap();
        assert_eq!(forced.character_id, "c3");
    }

    #[test]
    fn persists_group_and_formats_speaker_block() {
        let dir = TempDataDir::new("group-chat");
        let mut svc = GroupChatService::load(dir.path());
        let saved = svc
            .upsert(GroupChatConfig {
                session_id: "s-group".into(),
                name: "学园修罗场".into(),
                member_ids: vec!["c1".into(), "c2".into()],
                strategy: "natural".into(),
                next_speaker_id: None,
                last_speaker_id: None,
                muted_ids: vec![],
                updated_at: String::new(),
            })
            .unwrap();
        assert_eq!(saved.member_ids.len(), 2);

        let reloaded = load_group_for_session(dir.path(), "s-group").unwrap();
        assert_eq!(reloaded.name, "学园修罗场");

        let members = vec![
            sample_char("c1", "矢车菊", "温柔"),
            sample_char("c2", "苏天晴", "元气"),
        ];
        let speaker = pick_group_speaker(&reloaded, "", &members).unwrap();
        let block = build_group_context_block(&reloaded, &speaker, &members, "千夏");
        assert!(block.contains("学园修罗场"));
        assert!(block.contains("矢车菊"));
        assert!(block.contains("千夏"));
    }
}
