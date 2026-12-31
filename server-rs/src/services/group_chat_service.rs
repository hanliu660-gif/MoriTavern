//! 多角色群聊服务（Phase 4.1 + ST 通用合卡生态）：
//!
//! 持久化至 `DATA_DIR/group_chats.json`（按 `session_id` 索引，单人会话零开销、零侵入）。
//! 支持四种通用发言/演出策略（`strategy`）：
//! - `ensemble`：同屏合写（导演自由调度所有在场角色同屏互动；点将条可临时聚光某位角色一轮）；
//! - `natural`：优先响应用户在最新消息中点名的角色，否则自动轮换避免同一角色连发；
//! - `round_robin`：按成员列表顺序轮流发言（自动跳过静音/背景卡）；
//! - `manual`：严格按玩家点将的 `next_speaker_id` 发言。
//!
//! 支持三种 SillyTavern 标准卡片合并模式（`generation_mode`）：
//! - `append_disabled`（默认，缓存最优）：固定顺序合并全部成员卡（含静音/背景卡）的完整设定与内嵌/绑定世界书进静态前缀；
//! - `append`：仅合并未静音的在场成员卡与世界书；
//! - `swap`：每轮仅加载当前发言单卡与其世界书（经典 ST Swap，极省 Token）。

use crate::models::types::CharacterRecord;
use crate::parsing::world_book::WorldEntry;
use crate::utils::fs_atomic::write_atomic;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

pub(crate) mod closing;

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
    /// ST 标准卡片合并模式：`append_disabled`（默认，含静音背景卡）| `append` | `swap`
    #[serde(default = "default_generation_mode")]
    pub generation_mode: String,
    #[serde(default)]
    pub next_speaker_id: Option<String>,
    #[serde(default)]
    pub last_speaker_id: Option<String>,
    #[serde(default)]
    pub muted_ids: Vec<String>,
    /// 可选：独立群聊舞台背景/共同场景（不绑死在任何单张角色卡原剧情中）
    #[serde(default)]
    pub stage_prompt: String,
    /// 是否合并各成员卡的内嵌/绑定世界书（默认 true，且始终自动过滤单卡 MVU/数值/状态栏系统条目；
    /// 跨卡混搭重型 RPG 卡时可设为 false，仅保留纯人设与全局世界书）
    #[serde(default = "default_merge_worldbooks")]
    pub merge_worldbooks: bool,
    #[serde(default)]
    pub updated_at: String,
}

fn default_strategy() -> String {
    "natural".to_string()
}

pub fn default_generation_mode() -> String {
    "append_disabled".to_string()
}

pub fn default_merge_worldbooks() -> bool {
    true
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending_close: Option<closing::PendingClose>,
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
        "ensemble" => "ensemble".to_string(),
        "round_robin" => "round_robin".to_string(),
        "manual" => "manual".to_string(),
        _ => "natural".to_string(),
    }
}

pub fn normalize_generation_mode(raw: &str) -> String {
    match raw.trim() {
        "swap" => "swap".to_string(),
        "append" => "append".to_string(),
        _ => "append_disabled".to_string(),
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
        cfg.generation_mode = normalize_generation_mode(&cfg.generation_mode);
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
        cfg.stage_prompt = cfg.stage_prompt.trim().chars().take(1200).collect();
        cfg.updated_at = chrono::Utc::now().to_rfc3339();
        self.put(cfg)
    }

    fn put(&mut self, cfg: GroupChatConfig) -> Result<GroupChatConfig, String> {
        let id = cfg.session_id.clone();
        let previous = self.store.groups.insert(id.clone(), cfg.clone());
        if let Err(error) = self.save() {
            if let Some(old) = previous {
                self.store.groups.insert(id, old);
            } else {
                self.store.groups.remove(&id);
            }
            return Err(error);
        }
        Ok(cfg)
    }

    pub fn set_next_speaker(
        &mut self,
        session_id: &str,
        speaker_id: Option<String>,
    ) -> Result<GroupChatConfig, String> {
        let Some(mut cfg) = self.get(session_id) else {
            return Err("当前会话不是群聊".into());
        };
        cfg.next_speaker_id = speaker_id.filter(|id| cfg.member_ids.contains(id));
        cfg.updated_at = chrono::Utc::now().to_rfc3339();
        self.put(cfg)
    }

    pub fn record_spoken(&mut self, session_id: &str, speaker_id: &str) {
        if let Some(mut cfg) = self.get(session_id) {
            cfg.last_speaker_id = Some(speaker_id.to_string());
            if cfg.strategy != "manual" {
                cfg.next_speaker_id = None;
            }
            cfg.updated_at = chrono::Utc::now().to_rfc3339();
            if self.put(cfg).is_err() {
                tracing::warn!("未能更新群聊发言顺序");
            }
        }
    }

    pub fn remove(&mut self, session_id: &str) -> Result<bool, String> {
        let Some(cfg) = self.store.groups.remove(session_id) else {
            return Ok(false);
        };
        if let Err(e) = self.save() {
            self.store.groups.insert(session_id.to_string(), cfg);
            return Err(e);
        }
        Ok(true)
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

fn str_field(raw: Option<&serde_json::Value>, key: &str) -> String {
    let Some(v) = raw else {
        return String::new();
    };
    v.get(key)
        .or_else(|| v.get("data").and_then(|d| d.get(key)))
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("")
        .to_string()
}

fn display_name(ch: &CharacterRecord) -> &str {
    if ch.chara_name.trim().is_empty() {
        ch.name.as_str()
    } else {
        ch.chara_name.as_str()
    }
}

/// 格式化单张成员卡的完整设定段（不截断 220 字，完整保留 description/personality/scenario）。
fn format_full_member_card(ch: &CharacterRecord, is_background: bool) -> String {
    let cname = display_name(ch);
    let role_label = if is_background {
        "（背景与世界观设定卡，仅提供规则/设定参考，不作为发言人物）"
    } else {
        "（在场角色）"
    };
    let mut parts = vec![format!("### {cname}{role_label}")];
    let desc = ch.description.trim();
    if !desc.is_empty() {
        parts.push(desc.to_string());
    }
    let personality = str_field(ch.data_raw.as_ref(), "personality");
    if !personality.is_empty() {
        parts.push(format!("性格特征：{personality}"));
    }
    let scenario = str_field(ch.data_raw.as_ref(), "scenario");
    if !scenario.is_empty() {
        parts.push(format!("场景背景：{scenario}"));
    }
    parts.join("\n")
}

/// 引擎上下文静态前缀所需的群聊合并产物（放置于历史之前，保证 Prefix Cache 稳定）。
pub struct GroupStaticOverlay {
    /// `swap` 模式下覆盖当前会话主卡为本轮发言单卡；`append`/`append_disabled` 下为 None。
    pub swap_character: Option<CharacterRecord>,
    /// 需要一并合并内嵌 `character_book` 与绑定独立世界书的成员卡（不含已由主卡加载者）。
    pub extra_worldbook_members: Vec<CharacterRecord>,
    /// 追加到静态 `chara_desc` 的其余成员完整设定块（按固定成员顺序，跨轮零抖动）。
    pub static_cards_appendix: Option<String>,
    /// 是否合并成员世界书（false 时仅保留纯人设与全局世界书，彻底隔离重型 RPG 原卡设定）。
    pub merge_worldbooks: bool,
}

/// 解析群聊的静态前缀合并产物（仅群聊会话返回 Some，单人会话零开销返回 None）。
pub fn resolve_group_static_overlay(
    data_dir: &Path,
    session_id: &str,
    primary_character_id: &str,
    user_input: &str,
    characters: &crate::services::character_service::CharacterService,
) -> Option<GroupStaticOverlay> {
    let cfg = load_group_for_session(data_dir, session_id)?;
    let members: Vec<CharacterRecord> = cfg
        .member_ids
        .iter()
        .filter_map(|id| characters.get(id))
        .collect();
    if members.is_empty() {
        return None;
    }
    let mode = normalize_generation_mode(&cfg.generation_mode);
    if mode == "swap" {
        let picked = pick_group_speaker(&cfg, user_input, &members)
            .and_then(|sp| members.iter().find(|c| c.id == sp.character_id).cloned());
        let swap_character = picked.filter(|c| c.id != primary_character_id);
        return Some(GroupStaticOverlay {
            swap_character,
            extra_worldbook_members: Vec::new(),
            static_cards_appendix: None,
            merge_worldbooks: cfg.merge_worldbooks,
        });
    }

    // append / append_disabled：固定按 member_ids 顺序收集静态设定与世界书，守住 Prefix Cache！
    let include_muted = mode == "append_disabled";
    let mut extra_wb_members = Vec::new();
    let mut active_sections = Vec::new();
    let mut bg_sections = Vec::new();

    for ch in &members {
        let is_muted = cfg.muted_ids.iter().any(|m| m == &ch.id);
        if is_muted && !include_muted {
            continue;
        }
        if ch.id != primary_character_id {
            if cfg.merge_worldbooks {
                extra_wb_members.push(ch.clone());
            }
            let card_text = format_full_member_card(ch, is_muted);
            if is_muted {
                bg_sections.push(card_text);
            } else {
                active_sections.push(card_text);
            }
        }
    }

    let mut blocks = Vec::new();
    if !active_sections.is_empty() {
        blocks.push(format!(
            "【同行/在场成员设定】\n{}",
            active_sections.join("\n\n")
        ));
    }
    if !bg_sections.is_empty() {
        blocks.push(format!(
            "【附加背景与世界观设定卡（仅提供设定与规则，请勿当作会说话的角色）】\n{}",
            bg_sections.join("\n\n")
        ));
    }
    // 将跨轮不变的群聊舞台规则（以及合写模式的群像演出指令）固定放进静态前缀，
    // 既能更快跨过模型端 Prefix Cache 门槛，又避免尾部动态块每轮移位导致上一条用户消息失效缓存。
    blocks.push(build_static_group_rules_block(&cfg, &members));
    let static_cards_appendix = if blocks.is_empty() {
        None
    } else {
        Some(blocks.join("\n\n"))
    };

    Some(GroupStaticOverlay {
        swap_character: None,
        extra_worldbook_members: extra_wb_members,
        static_cards_appendix,
        merge_worldbooks: cfg.merge_worldbooks,
    })
}

/// 合并多张成员卡的内嵌 `character_book` 与绑定独立世界书（按 `(comment, content)` 去重，避免全局世界书重复注入）。
pub fn extend_group_worldbook_entries(
    entries: &mut Vec<WorldEntry>,
    extra_members: &[CharacterRecord],
    world_books: &crate::services::world_book_service::WorldBookService,
) {
    if extra_members.is_empty() {
        return;
    }
    let mut seen: HashSet<(String, String)> = entries
        .iter()
        .map(|e| (e.comment.clone(), e.content.clone()))
        .collect();
    for ch in extra_members {
        if let Some(raw) = ch.data_raw.as_ref() {
            for e in crate::parsing::world_book::character_book_entries(raw) {
                if crate::services::character_extract::is_solo_rpg_system_entry(&e) {
                    continue;
                }
                if seen.insert((e.comment.clone(), e.content.clone())) {
                    entries.push(e);
                }
            }
        }
        for e in world_books.collect_entries_for_character(&ch.id) {
            if crate::services::character_extract::is_solo_rpg_system_entry(&e) {
                continue;
            }
            if seen.insert((e.comment.clone(), e.content.clone())) {
                entries.push(e);
            }
        }
    }
}

/// 组装固定不变的群聊舞台/成员/合写规则段（放进静态前缀，跨轮零抖动、最大化 Prefix Cache 命中）。
fn build_static_group_rules_block(cfg: &GroupChatConfig, members: &[CharacterRecord]) -> String {
    let mut active_names = Vec::new();
    let mut bg_names = Vec::new();
    for ch in members {
        let cname = display_name(ch).to_string();
        if cfg.muted_ids.iter().any(|m| m == &ch.id) {
            bg_names.push(cname);
        } else {
            active_names.push(cname);
        }
    }
    let mut lines = Vec::new();
    lines.push(format!("【多角色群聊场景：{}】", cfg.name));
    if !active_names.is_empty() {
        lines.push(format!("当前在场可发言角色：{}", active_names.join("、")));
    }
    if !bg_names.is_empty() {
        lines.push(format!(
            "静音/背景设定卡（仅作世界观与规则生效，严禁当作会说话的人物）：{}",
            bg_names.join("、")
        ));
    }
    if !cfg.stage_prompt.trim().is_empty() {
        lines.push(format!(
            "【群聊舞台与共同场景】\n{}",
            cfg.stage_prompt.trim()
        ));
    }
    lines.push(
        "【独立群聊舞台规则】本会话是独立的多角色跨卡群聊舞台。请以当前群聊剧情与共同场景为最高依据，自然融合各位在场角色的性格、外貌、称呼与口吻；不要强行套用某张单人卡自带的独有生存惩罚/状态栏/数值变量/固定单线剧情去覆盖其他角色，也不要把其他角色改写成某张卡的专属 NPC。".to_string()
    );
    if cfg.strategy == "ensemble" {
        lines.push(
            "【群像同屏演出指令】在未额外指定单人点将时，你可以在本轮自然调度以上所有在场角色同屏互动、对话与行动，分别保持各自鲜明的性格与口吻；不要替玩家代写台词与决定。".to_string()
        );
    }
    lines.join("\n")
}

/// 组装多角色群聊动态调度提示段（仅群聊会话尾部注入，不污染静态前缀缓存；单人会话永不触发）。
pub fn build_group_context_block(
    cfg: &GroupChatConfig,
    speaker: Option<&GroupSpeakerChoice>,
    members: &[CharacterRecord],
    user_name: &str,
) -> String {
    let mut active_names = Vec::new();
    let mut bg_names = Vec::new();
    for ch in members {
        let cname = display_name(ch).to_string();
        if cfg.muted_ids.iter().any(|m| m == &ch.id) {
            bg_names.push(cname);
        } else {
            active_names.push(cname);
        }
    }

    let mut lines = Vec::new();
    lines.push(format!("【多角色群聊场景：{}】", cfg.name));
    if !active_names.is_empty() {
        lines.push(format!("当前在场可发言角色：{}", active_names.join("、")));
    }
    if !bg_names.is_empty() {
        lines.push(format!(
            "静音/背景设定卡（仅作世界观与规则生效，严禁当作会说话的人物）：{}",
            bg_names.join("、")
        ));
    }
    if !cfg.stage_prompt.trim().is_empty() {
        lines.push(format!(
            "【群聊舞台与共同场景】\n{}",
            cfg.stage_prompt.trim()
        ));
    }
    lines.push(
        "【独立群聊舞台规则】本会话是独立的多角色跨卡群聊舞台。请以当前群聊剧情与共同场景为最高依据，自然融合各位在场角色的性格、外貌、称呼与口吻；不要强行套用某张单人卡自带的独有生存惩罚/状态栏/数值变量/固定单线剧情去覆盖其他角色，也不要把其他角色改写成某张卡的专属 NPC。".to_string()
    );

    let mode = normalize_generation_mode(&cfg.generation_mode);
    // 在 swap 模式下，除当前发言者外的其他卡片未进静态前缀，给一行极简名单即可，避免串戏
    if mode == "swap" {
        for ch in members {
            let is_muted = cfg.muted_ids.iter().any(|m| m == &ch.id);
            if is_muted {
                continue;
            }
            if speaker.is_some_and(|sp| sp.character_id == ch.id) {
                continue;
            }
            let desc = excerpt(&ch.description, 120);
            if !desc.is_empty() {
                lines.push(format!("- 同场人物「{}」简介：{desc}", display_name(ch)));
            }
        }
    }

    let is_ensemble = cfg.strategy == "ensemble" && cfg.next_speaker_id.is_none();
    if is_ensemble {
        lines.push(format!(
            "【群像同屏演出指令】你可以在本轮自然调度以上所有在场角色同屏互动、对话与行动，分别保持各自鲜明的性格与口吻；不要替玩家「{user_name}」代写台词与决定。"
        ));
    } else if let Some(sp) = speaker {
        lines.push(format!(
            "【本轮发言指令】现在轮到「{}」发言。请完全以「{}」的性格、口吻与视角回应当前剧情，自然与「{}」及其他在场角色互动；不要替其他在场成员或「{}」代写长段台词与动作，也不要在正文开头自己重复写「[{}]:」前缀。",
            sp.name, sp.name, user_name, user_name, sp.name
        ));
    }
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

fn active_speakers_map(
) -> &'static std::sync::Mutex<std::collections::HashMap<String, GroupSpeakerChoice>> {
    static MAP: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, GroupSpeakerChoice>>,
    > = std::sync::OnceLock::new();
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
#[allow(clippy::too_many_arguments)]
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
        let mode = normalize_generation_mode(&cfg.generation_mode);
        let is_pure_ensemble = cfg.strategy == "ensemble" && cfg.next_speaker_id.is_none();
        if is_pure_ensemble {
            // 非 swap 模式下，静态舞台与合写指令已固化在 static_cards_appendix 中，无需尾部动态块（100% 锁死前缀缓存）
            if mode == "swap" {
                parts.push(build_group_context_block(&cfg, None, &members, user_name));
            }
        } else if let Some(speaker) = pick_group_speaker(&cfg, user_input, &members) {
            set_active_speaker(session_id, speaker.clone());
            if mode == "swap" {
                parts.push(build_group_context_block(
                    &cfg,
                    Some(&speaker),
                    &members,
                    user_name,
                ));
            } else {
                parts.push(format!(
                    "【本轮发言指令】现在轮到「{}」发言。请完全以「{}」的性格、口吻与视角回应当前剧情，自然与「{}」及其他在场角色互动；不要替其他在场成员或「{}」代写长段台词与动作，也不要在正文开头自己重复写「[{}]:」前缀。",
                    speaker.name, speaker.name, user_name, user_name, speaker.name
                ));
            }
        }
        // 为历史助手消息补 `[发言人]: ` 前缀，防止多角色串角（纯群像同屏回复不带 speaker_name 故原样保留）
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
            obj.insert(
                "speaker_avatar".to_string(),
                serde_json::Value::String(av.clone()),
            );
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
            tags: vec![],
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
            generation_mode: default_generation_mode(),
            next_speaker_id: None,
            last_speaker_id: Some("c1".into()),
            muted_ids: vec!["c2".into()],
            stage_prompt: String::new(),
            merge_worldbooks: true,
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
    fn persists_group_and_formats_speaker_and_ensemble_blocks() {
        let dir = TempDataDir::new("group-chat");
        let mut svc = GroupChatService::load(dir.path());
        let saved = svc
            .upsert(GroupChatConfig {
                session_id: "s-group".into(),
                name: "学园修罗场".into(),
                member_ids: vec!["c1".into(), "c2".into(), "c3".into()],
                strategy: "ensemble".into(),
                generation_mode: "append_disabled".into(),
                next_speaker_id: None,
                last_speaker_id: None,
                muted_ids: vec!["c3".into()],
                stage_prompt: "海边夏令营的星空露台，大家围坐在一起吃烧烤。".into(),
                merge_worldbooks: false,
                updated_at: String::new(),
            })
            .unwrap();
        assert_eq!(saved.member_ids.len(), 3);
        assert_eq!(saved.strategy, "ensemble");
        assert_eq!(saved.generation_mode, "append_disabled");
        assert!(!saved.merge_worldbooks);
        assert!(saved.stage_prompt.contains("海边夏令营"));

        let reloaded = load_group_for_session(dir.path(), "s-group").unwrap();
        assert_eq!(reloaded.name, "学园修罗场");

        let members = vec![
            sample_char("c1", "林小鱼", "亲姐姐"),
            sample_char("c2", "矢车菊", "协会会长"),
            sample_char("c3", "现代世界观", "世界观规则设定卡"),
        ];
        // ensemble 模式下，未点将时生成群像同屏指令，并把静音卡清晰标为背景设定卡，且注入独立舞台规则
        let ensemble_block = build_group_context_block(&reloaded, None, &members, "千夏");
        assert!(ensemble_block.contains("群像同屏演出指令"));
        assert!(ensemble_block.contains("静音/背景设定卡"));
        assert!(ensemble_block.contains("现代世界观"));
        assert!(ensemble_block.contains("独立群聊舞台规则"));
        assert!(ensemble_block.contains("海边夏令营"));

        // 显式点将后切为单角色聚光指令
        let speaker = pick_group_speaker(&reloaded, "", &members).unwrap();
        let mut spotlight_cfg = reloaded.clone();
        spotlight_cfg.next_speaker_id = Some(speaker.character_id.clone());
        let spotlight_block =
            build_group_context_block(&spotlight_cfg, Some(&speaker), &members, "千夏");
        assert!(spotlight_block.contains("本轮发言指令"));
        assert!(spotlight_block.contains("林小鱼"));
    }

    #[test]
    fn formats_full_member_card_without_220_char_truncation() {
        let long_desc = "这是一段超过三百字的完整角色设定详情。".repeat(20);
        let ch = sample_char("c2", "矢车菊", &long_desc);
        let active_text = format_full_member_card(&ch, false);
        assert!(active_text.contains(&long_desc));
        assert!(active_text.contains("在场角色"));

        let bg_text = format_full_member_card(&ch, true);
        assert!(bg_text.contains("背景与世界观设定卡"));
    }

    #[test]
    fn group_worldbook_merge_filters_solo_rpg_system_entries() {
        let dir = TempDataDir::new("group-wb-filter");
        let db =
            std::sync::Arc::new(crate::models::db::Db::open(&dir.join("kedai.db"), &dir).unwrap());
        let wb_svc = crate::services::world_book_service::WorldBookService::new(db);
        let mut heavy = sample_char("c_heavy", "某重型RPG", "世界观简介");
        heavy.data_raw = Some(serde_json::json!({
            "data": {
                "character_book": {
                    "entries": [
                        { "uid": 1, "comment": "[InitVar]初始化", "content": "P点=5", "constant": true, "enabled": true },
                        { "uid": 2, "comment": "[mvu_update]变量更新规则", "content": "每次更新数值", "constant": true, "enabled": true },
                        { "uid": 3, "comment": "星宫澪", "content": "温柔粉发少女，擅长照顾同伴", "constant": true, "enabled": true }
                    ]
                }
            }
        }));
        let mut entries = Vec::new();
        extend_group_worldbook_entries(&mut entries, &[heavy], &wb_svc);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].comment, "星宫澪");
    }
}
