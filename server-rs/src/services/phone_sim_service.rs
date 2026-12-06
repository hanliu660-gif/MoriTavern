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
    let sys = "你是角色扮演剧情的社交媒体模拟器。请以具体出场角色的口吻发一条贴合当下剧情的「微信朋友圈」动态。\
        重要规则：\
        1. 如果「参考卡片名」是故事书名/剧情标题/多人世界观卡（例如包含「记」「传」「录」「物语」「日常」或明显不是人名），请从最近剧情中选择此刻最可能发这条朋友圈的具体人物真名填入 author 字段，严禁把故事书名当作发帖人！\
        2. 正文要像真人随手发的朋友圈（口语化、有情绪、有生活细节、40~140字），绝对不要写成旁白或小说总结。\
        3. npc_likes 只能填认识发帖人的其他剧情熟人名字（0~3个），绝对不要填发帖人自己，也绝对不要填玩家本人或「我」「你」。\
        严格输出一个 JSON 对象，不要附加解释，格式如下：\
        {\"author\":\"发帖角色真名\",\"content\":\"朋友圈正文\",\"location\":\"可选地点如宿舍楼下/咖啡馆\",\"mood\":\"简短心情标签如微醺/小得意\",\"npc_likes\":[\"可选熟人名\"]}";
    let user = format!(
        "参考卡片名：{author_name}\n角色/世界观摘要：{author_desc}\n玩家称呼：{user_name}\n\n最近剧情片段：\n{recent_story}\n\n请生成一条此刻最贴合剧情的朋友圈 JSON："
    );
    (sys.to_string(), user)
}

pub fn build_moment_reply_prompt(
    author_name: &str,
    author_desc: &str,
    user_name: &str,
    moment_content: &str,
    existing_comments: &[MomentComment],
    user_comment: &str,
    recent_story: &str,
) -> (String, String) {
    let sys = "你是角色扮演中的发帖角色本人。玩家刚刚在你的朋友圈下面留了评论，请以你鲜明的性格与口吻直接回复这条评论。\
        硬性要求：\
        1. 严禁复述、改写或照抄你自己刚才发的朋友圈原文！也严禁重复前面评论里已经说过的话！\
        2. 必须紧扣玩家最新那句评论直接接话（回应疑问、撒娇、吐槽、反问、调侃或补充一个新细节）。\
        3. 像真实微信评论区聊天一样简短自然（15~75字），只输出回复正文，不要加引号、人名前缀或解释。";
    let history = if existing_comments.is_empty() {
        "（暂无历史评论）".to_string()
    } else {
        existing_comments
            .iter()
            .rev()
            .take(6)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|c| format!("- {}：{}", c.author, c.content.trim()))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let story_snippet: String = recent_story.chars().take(600).collect();
    let user = format!(
        "发帖角色：{author_name}\n人设：{author_desc}\n近期剧情背景：{story_snippet}\n\n你发的朋友圈（请勿复述原话）：{moment_content}\n已有评论记录：\n{history}\n\n{user_name} 刚刚的新评论：{user_comment}\n\n请直接写出「{author_name}」对这条新评论的回复："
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
        如果「参考卡片名」是故事书名/多人世界观卡而非具体人名，请从最近剧情中选定写这篇日记的具体出场角色真名填入 author 字段。\
        要求：真情实感、有反差感与细腻细节（120~260字），严禁跳出角色视角。\
        严格输出 JSON：{\"author\":\"写日记的角色真名\",\"title\":\"简短日记标题\",\"mood\":\"心情词\",\"content\":\"第一人称日记正文\"}";
    let user = format!(
        "参考卡片名：{author_name}\n人设：{author_desc}\n玩家：{user_name}\n\n刚刚发生的剧情：\n{recent_story}\n\n请写出此刻的私密日记 JSON："
    );
    (sys.to_string(), user)
}

/// 清洗并过滤模型返回的 NPC 点赞列表：剔除发帖人自己、玩家本人、泛称（「我」「你」「用户」）并去重。
pub fn sanitize_npc_likes(
    raw_likes: Vec<String>,
    author_name: &str,
    card_name: &str,
    user_name: &str,
) -> Vec<String> {
    let blocked: Vec<&str> = [author_name, card_name, user_name, "我", "你", "用户", "玩家"]
        .into_iter()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let mut out = Vec::new();
    for item in raw_likes {
        let name = item.trim();
        if name.is_empty() || name.chars().count() > 24 {
            continue;
        }
        if blocked.iter().any(|b| b.eq_ignore_ascii_case(name)) {
            continue;
        }
        if !out.iter().any(|x: &String| x == name) {
            out.push(name.to_string());
        }
        if out.len() >= 5 {
            break;
        }
    }
    out
}

/// 解析模型返回的真实角色发帖名：若非空、非玩家名/泛称且长度合理则采用，否则回退卡片默认名。
pub fn resolve_author_override(
    candidate: Option<&str>,
    fallback: &str,
    user_name: &str,
) -> String {
    let Some(raw) = candidate else {
        return fallback.to_string();
    };
    let clean = raw
        .trim()
        .trim_matches('"')
        .trim_matches('「')
        .trim_matches('」')
        .trim();
    if clean.is_empty() || clean.chars().count() > 24 {
        return fallback.to_string();
    }
    let blocked = [user_name.trim(), "我", "你", "用户", "玩家", "系统", "旁白"];
    if blocked
        .iter()
        .any(|b| !b.is_empty() && b.eq_ignore_ascii_case(clean))
    {
        return fallback.to_string();
    }
    clean.to_string()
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

    #[test]
    fn resolves_real_character_author_and_filters_self_and_user_likes() {
        assert_eq!(
            resolve_author_override(Some("矢车菊"), "矢车菊堕落记", "千夏"),
            "矢车菊"
        );
        // 拒绝玩家本人或泛称冒充发帖角色
        assert_eq!(
            resolve_author_override(Some("千夏"), "矢车菊堕落记", "千夏"),
            "矢车菊堕落记"
        );
        assert_eq!(
            resolve_author_override(Some("我"), "矢车菊", "千夏"),
            "矢车菊"
        );

        let cleaned = sanitize_npc_likes(
            vec![
                "我".into(),
                "千夏".into(),
                "矢车菊".into(),
                "矢车菊堕落记".into(),
                "苏天晴".into(),
                "苏天晴".into(),
                "林小鱼".into(),
            ],
            "矢车菊",
            "矢车菊堕落记",
            "千夏",
        );
        assert_eq!(cleaned, vec!["苏天晴".to_string(), "林小鱼".to_string()]);
    }

    #[test]
    fn moment_reply_prompt_carries_thread_history_and_anti_repeat_rule() {
        let prior = vec![
            MomentComment {
                id: "c1".into(),
                author: "千夏".into(),
                is_user: true,
                content: "怎么偷偷发朋友圈".into(),
                created_at: "2026-12-06T01:00:00Z".into(),
            },
            MomentComment {
                id: "c2".into(),
                author: "矢车菊".into(),
                is_user: false,
                content: "明明是光明正大发的！".into(),
                created_at: "2026-12-06T01:01:00Z".into(),
            },
        ];
        let (sys, usr) = build_moment_reply_prompt(
            "矢车菊",
            "协会会长",
            "千夏",
            "被子全被抢走了",
            &prior,
            "下次我给你盖",
            "卧室台灯亮着",
        );
        assert!(sys.contains("严禁复述"));
        assert!(usr.contains("明明是光明正大发的"));
        assert!(usr.contains("下次我给你盖"));
    }
}
