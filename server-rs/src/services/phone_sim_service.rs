//! 剧情联动小手机服务（Phase 4.2：朋友圈 / 角色内心日记 / 小剧场番外）。
//!
//! 设计原则：
//! - 全局默认关闭（`enabled: false`），开启前对主界面零视觉痕迹；
//! - 每会话独立落盘至 `DATA_DIR/phone_sim/<session_id>.json`，绝不污染主聊天记录；
//! - 复用独立副 API（`connection_id` + `model_override`），留空则沿用当前连接；
//! - 可选轻量回灌最新 2 条朋友圈与玩家评论到主线上下文（`inject_moments_into_chat`，默认关）。

use crate::utils::fs_atomic::write_atomic;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const PHONE_SIM_CONFIG_FILE: &str = "phone_sim_config.json";
const PHONE_SIM_DIR: &str = "phone_sim";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhoneSimConfig {
    /// 全局是否启用剧情小手机快捷入口（默认关闭，开启即用）
    #[serde(default)]
    pub enabled: bool,
    /// 独立副 API 连接 ID（空串表示跟随当前主连接）
    #[serde(default)]
    pub connection_id: String,
    /// 副模型名称覆盖（空串表示用所选连接默认模型）
    #[serde(default)]
    pub model_override: String,
    /// 是否将最新 2 条朋友圈及玩家互动轻量回灌到主聊天上下文（默认关）
    #[serde(default)]
    pub inject_moments_into_chat: bool,
}

impl Default for PhoneSimConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            connection_id: String::new(),
            model_override: String::new(),
            inject_moments_into_chat: false,
        }
    }
}

impl PhoneSimConfig {
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join(PHONE_SIM_CONFIG_FILE);
        std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str::<Self>(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        let mut clean = self.clone();
        clean.connection_id = clean.connection_id.trim().to_string();
        clean.model_override = clean.model_override.trim().to_string();
        let text = serde_json::to_string_pretty(&clean).map_err(|e| e.to_string())?;
        write_atomic(&data_dir.join(PHONE_SIM_CONFIG_FILE), text.as_bytes())
            .map_err(|e| format!("保存剧情小手机配置失败: {e}"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MomentComment {
    pub id: String,
    pub author: String,
    pub is_user: bool,
    pub content: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhoneMoment {
    pub id: String,
    pub author_name: String,
    #[serde(default)]
    pub author_avatar: Option<String>,
    pub content: String,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub mood: String,
    #[serde(default)]
    pub liked_by_user: bool,
    #[serde(default)]
    pub likes: Vec<String>,
    #[serde(default)]
    pub comments: Vec<MomentComment>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecretDiaryEntry {
    pub id: String,
    pub author_name: String,
    pub title: String,
    #[serde(default)]
    pub mood: String,
    pub content: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MiniTheaterEntry {
    pub id: String,
    pub theme: String,
    pub title: String,
    pub content: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SessionPhoneData {
    #[serde(default)]
    pub moments: Vec<PhoneMoment>,
    #[serde(default)]
    pub diaries: Vec<SecretDiaryEntry>,
    #[serde(default)]
    pub theaters: Vec<MiniTheaterEntry>,
}

fn safe_session_file(data_dir: &Path, session_id: &str) -> Result<PathBuf, String> {
    let safe: String = session_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if safe.is_empty() {
        return Err("无效的 session_id".into());
    }
    Ok(data_dir.join(PHONE_SIM_DIR).join(format!("{safe}.json")))
}

pub fn load_session_phone_data(data_dir: &Path, session_id: &str) -> SessionPhoneData {
    let Ok(path) = safe_session_file(data_dir, session_id) else {
        return SessionPhoneData::default();
    };
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str::<SessionPhoneData>(&t).ok())
        .unwrap_or_default()
}

pub fn save_session_phone_data(
    data_dir: &Path,
    session_id: &str,
    data: &SessionPhoneData,
) -> Result<(), String> {
    let path = safe_session_file(data_dir, session_id)?;
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let text = serde_json::to_string_pretty(data).map_err(|e| e.to_string())?;
    write_atomic(&path, text.as_bytes()).map_err(|e| format!("保存小手机数据失败: {e}"))
}

/// 若开启「朋友圈轻量回灌主线」，生成不超过 ~360 字的紧凑背景摘要（未开启或无动态返回 None）。
pub fn build_moments_injection_block(data_dir: &Path, session_id: &str) -> Option<String> {
    let cfg = PhoneSimConfig::load(data_dir);
    if !cfg.enabled || !cfg.inject_moments_into_chat {
        return None;
    }
    let data = load_session_phone_data(data_dir, session_id);
    if data.moments.is_empty() {
        return None;
    }
    let mut lines = vec!["【角色最近的朋友圈动态（背景参考，自然带过勿生硬复述）】".to_string()];
    for m in data.moments.iter().take(2) {
        let like_note = if m.liked_by_user { "（用户点过赞）" } else { "" };
        lines.push(format!("- {}：{}{}", m.author_name, m.content.trim(), like_note));
        for c in m.comments.iter().rev().take(2).rev() {
            lines.push(format!("  · {} 评论：{}", c.author, c.content.trim()));
        }
    }
    Some(lines.join("\n"))
}

/// 从可能夹带 Markdown 代码块或思考标签的模型回复中宽松提取 JSON 对象。
pub fn extract_json_object(raw: &str) -> Option<Value> {
    let cleaned = crate::services::compaction_prefs::clean_message_for_compaction(raw);
    if let Ok(v) = serde_json::from_str::<Value>(&cleaned) {
        if v.is_object() {
            return Some(v);
        }
    }
    let start = cleaned.find('{')?;
    let end = cleaned.rfind('}')?;
    if end <= start {
        return None;
    }
    serde_json::from_str::<Value>(&cleaned[start..=end])
        .ok()
        .filter(|v| v.is_object())
}

pub fn build_moment_prompt(
    author_name: &str,
    author_desc: &str,
    user_name: &str,
    recent_story: &str,
) -> (String, String) {
    let sys = "你是角色扮演剧情的社交媒体模拟器。请以角色的口吻发一条贴合当下剧情的「微信朋友圈」动态。\
        要求：像真人随手发的朋友圈（口语化、有情绪、有生活细节、40~140字），绝对不要写成旁白或小说总结。\
        严格输出一个 JSON 对象，不要附加解释，格式如下：\
        {\"content\":\"朋友圈正文\",\"location\":\"可选地点如宿舍楼下/咖啡馆\",\"mood\":\"简短心情标签如微醺/小得意\",\"npc_likes\":[\"可选熟人名\"]}";
    let user = format!(
        "发帖角色：{author_name}\n角色人设摘要：{author_desc}\n玩家称呼：{user_name}\n\n最近剧情片段：\n{recent_story}\n\n请生成一条「{author_name}」此刻会发的朋友圈 JSON："
    );
    (sys.to_string(), user)
}

pub fn build_moment_reply_prompt(
    author_name: &str,
    author_desc: &str,
    user_name: &str,
    moment_content: &str,
    user_comment: &str,
) -> (String, String) {
    let sys = "你是角色扮演中的角色本人。玩家刚刚在你的朋友圈下面留了评论，请以角色鲜明的性格与口吻回复这一条评论。\
        要求：自然简短（15~80字）、像真实微信评论区互动，只输出回复正文，不要加引号、人名前缀或解释。";
    let user = format!(
        "角色：{author_name}\n人设：{author_desc}\n你发的朋友圈：{moment_content}\n{user_name} 的评论：{user_comment}\n\n请直接写出「{author_name}」的评论回复："
    );
    (sys.to_string(), user)
}

pub fn build_diary_prompt(
    author_name: &str,
    author_desc: &str,
    user_name: &str,
    recent_story: &str,
) -> (String, String) {
    let sys = "你是角色扮演中的「私密备忘录 / 内心日记」执笔者。请用第一人称（「我」）写下角色此刻藏在心底、没直接对玩家说出口的真实想法、情绪波动、小心思或计划。\
        要求：真情实感、有反差感与细腻细节（120~260字），严禁跳出角色视角。\
        严格输出 JSON：{\"title\":\"简短日记标题\",\"mood\":\"心情词\",\"content\":\"第一人称日记正文\"}";
    let user = format!(
        "角色：{author_name}\n人设：{author_desc}\n玩家：{user_name}\n\n刚刚发生的剧情：\n{recent_story}\n\n请写出「{author_name}」此刻的私密日记 JSON："
    );
    (sys.to_string(), user)
}

pub fn build_theater_prompt(
    author_name: &str,
    author_desc: &str,
    user_name: &str,
    theme: &str,
    recent_story: &str,
) -> (String, String) {
    let sys = "你是角色扮演番外小剧场编剧。请围绕指定主题，创作一段独立完整、有画面感与情绪张力的短篇小剧场（300~550字），不破坏主线设定但自成一篇彩蛋番外。\
        严格输出 JSON：{\"title\":\"小剧场标题\",\"content\":\"小剧场正文（可含自然分段与对话）\"}";
    let user = format!(
        "主角：{author_name} 与 {user_name}\n角色人设：{author_desc}\n小剧场主题：{theme}\n\n当前主线氛围参考：\n{recent_story}\n\n请生成小剧场 JSON："
    );
    (sys.to_string(), user)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::test_support::TempDataDir;

    #[test]
    fn phone_config_and_session_data_roundtrip_with_injection_guard() {
        let dir = TempDataDir::new("phone-sim");
        let cfg = PhoneSimConfig::load(dir.path());
        assert!(!cfg.enabled);
        assert!(!cfg.inject_moments_into_chat);

        let mut data = SessionPhoneData::default();
        data.moments.push(PhoneMoment {
            id: "m1".into(),
            author_name: "矢车菊".into(),
            author_avatar: None,
            content: "今天的桂花酒酿特别甜，想留一碗给某人。".into(),
            location: "厨房".into(),
            mood: "开心".into(),
            liked_by_user: true,
            likes: vec!["千夏".into()],
            comments: vec![],
            created_at: "2026-12-06T01:00:00Z".into(),
        });
        save_session_phone_data(dir.path(), "sess-1", &data).unwrap();

        // 默认关闭时不注入主线
        assert!(build_moments_injection_block(dir.path(), "sess-1").is_none());

        // 开启且勾选回灌后注入
        let enabled_cfg = PhoneSimConfig {
            enabled: true,
            inject_moments_into_chat: true,
            ..Default::default()
        };
        enabled_cfg.save(dir.path()).unwrap();
        let injected = build_moments_injection_block(dir.path(), "sess-1").unwrap();
        assert!(injected.contains("矢车菊"));
        assert!(injected.contains("用户点过赞"));
    }

    #[test]
    fn extracts_json_object_even_with_think_and_fences() {
        let raw = "<think>构思中</think>\n```json\n{\"title\":\"雨夜\",\"content\":\"窗外下着雨\"}\n```";
        let v = extract_json_object(raw).unwrap();
        assert_eq!(v["title"], "雨夜");
    }
}
