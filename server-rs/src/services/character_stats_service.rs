// 角色档案深度统计、会话摘录与双轨游玩时长服务（Character Hub）
// - 活跃游玩时长持久化于 DATA_DIR/character_playtime.json（零 SQLite Schema 变更，与 branch_meta.json 同构）
// - 双轨融合：tracked_since 之前的历史消息按会话间隔聚类回推，之后走前台活跃心跳实测，绝不重复计算
// - 字数与末句摘录复用 strip_dirty_tags_for_reading 剥离 <think> / <UpdateVariable> / 内联生图标签
use crate::models::db::{now_iso, Db};
use crate::services::branch_meta_service::{strip_dirty_tags_for_reading, BranchMetaService};
use crate::utils::fs_atomic::write_atomic;
use chrono::{DateTime, NaiveDateTime, Utc};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

const FILE_NAME: &str = "character_playtime.json";
/// 单次前端心跳允许累加的最大秒数（防休眠唤醒或异常参数导致时长暴涨）
const MAX_HEARTBEAT_DELTA_SECS: u64 = 180;
/// 历史消息间隔归为同一次连续游玩的最大间隙（15 分钟）
const HISTORICAL_SESSION_GAP_SECS: i64 = 15 * 60;
/// 连续对话单轮保底估算秒数（兼容 ST/TT 批量导入同时间戳聊天记录）
const HISTORICAL_MIN_TURN_SECS: u64 = 30;
/// 跨会话回归首轮或单条消息会话的估算秒数
const HISTORICAL_RETURN_TURN_SECS: u64 = 60;
const HISTORICAL_SINGLE_MSG_SECS: u64 = 45;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct CharacterPlaytimeEntry {
    #[serde(default)]
    pub tracked_seconds: u64,
    #[serde(default)]
    pub tracked_since_epoch: Option<i64>,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub sessions: HashMap<String, u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterOverviewStats {
    pub playtime_seconds: u64,
    pub tracked_playtime_seconds: u64,
    pub estimated_playtime_seconds: u64,
    pub total_chars: usize,
    pub assistant_chars: usize,
    pub user_chars: usize,
    pub assistant_ratio: u8,
    pub user_ratio: u8,
    pub message_count: usize,
    pub assistant_messages: usize,
    pub user_messages: usize,
    pub session_count: usize,
    pub total_bytes: u64,
    pub last_active_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterSessionSummary {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub message_count: usize,
    pub char_count: usize,
    pub assistant_chars: usize,
    pub user_chars: usize,
    pub storage_bytes: u64,
    pub last_excerpt: String,
    pub last_role: Option<String>,
    pub is_latest: bool,
    pub parent_session_id: Option<String>,
    pub branch_label: String,
    pub starred: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterOverview {
    pub character_id: String,
    pub tags: Vec<String>,
    pub embedded_worldbook_entries: usize,
    pub greeting_count: usize,
    pub stats: CharacterOverviewStats,
    pub sessions: Vec<CharacterSessionSummary>,
}

pub struct CharacterPlaytimeService {
    path: PathBuf,
    entries: HashMap<String, CharacterPlaytimeEntry>,
}

impl CharacterPlaytimeService {
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE_NAME);
        let entries = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<HashMap<String, CharacterPlaytimeEntry>>(&s).ok())
            .unwrap_or_default();
        Self { path, entries }
    }

    pub fn reload(&mut self) {
        if let Ok(raw) = fs::read_to_string(&self.path) {
            if let Ok(parsed) =
                serde_json::from_str::<HashMap<String, CharacterPlaytimeEntry>>(&raw)
            {
                self.entries = parsed;
            }
        }
    }

    fn save(&self) -> Result<(), String> {
        let body = serde_json::to_string_pretty(&self.entries)
            .map_err(|e| format!("序列化游玩时长失败: {e}"))?;
        write_atomic(&self.path, body.as_bytes()).map_err(|e| format!("保存游玩时长失败: {e}"))
    }

    pub fn get(&self, character_id: &str) -> CharacterPlaytimeEntry {
        self.entries.get(character_id).cloned().unwrap_or_default()
    }

    pub fn record(
        &mut self,
        character_id: &str,
        session_id: Option<&str>,
        delta_seconds: u64,
    ) -> Result<CharacterPlaytimeEntry, String> {
        let clamped = delta_seconds.min(MAX_HEARTBEAT_DELTA_SECS);
        if clamped == 0 {
            return Ok(self.get(character_id));
        }
        let now_epoch = Utc::now().timestamp();
        let entry = self.entries.entry(character_id.to_string()).or_default();
        if entry.tracked_since_epoch.is_none() {
            entry.tracked_since_epoch = Some(now_epoch.saturating_sub(clamped as i64));
        }
        entry.tracked_seconds = entry.tracked_seconds.saturating_add(clamped);
        entry.updated_at = now_iso();
        if let Some(sid) = session_id.map(str::trim).filter(|s| !s.is_empty()) {
            let slot = entry.sessions.entry(sid.to_string()).or_insert(0);
            *slot = slot.saturating_add(clamped);
        }
        let snapshot = entry.clone();
        self.save()?;
        Ok(snapshot)
    }

    pub fn remove_character(&mut self, character_id: &str) {
        if self.entries.remove(character_id).is_some() {
            let _ = self.save();
        }
    }
}

/// 解析常见 ISO-8601 / SQLite 日期时间字符串为 UTC 秒级时间戳。
pub fn parse_iso_epoch(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.timestamp());
    }
    for fmt in [
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
    ] {
        if let Ok(ndt) = NaiveDateTime::parse_from_str(trimmed, fmt) {
            return Some(ndt.and_utc().timestamp());
        }
    }
    None
}

/// 按会话时间戳聚类估算历史游玩秒数（仅计入 `cutoff_epoch` 之前的消息）。
pub fn estimate_historical_playtime_seconds(
    per_session_timestamps: &HashMap<String, Vec<i64>>,
    cutoff_epoch: Option<i64>,
) -> u64 {
    let mut total: u64 = 0;
    for timestamps in per_session_timestamps.values() {
        let mut filtered: Vec<i64> = timestamps
            .iter()
            .copied()
            .filter(|ts| cutoff_epoch.is_none_or(|cut| *ts < cut))
            .collect();
        if filtered.is_empty() {
            continue;
        }
        filtered.sort_unstable();
        if filtered.len() == 1 {
            total = total.saturating_add(HISTORICAL_SINGLE_MSG_SECS);
            continue;
        }
        total = total.saturating_add(HISTORICAL_MIN_TURN_SECS);
        for pair in filtered.windows(2) {
            let gap = pair[1].saturating_sub(pair[0]);
            if gap <= HISTORICAL_SESSION_GAP_SECS {
                total = total.saturating_add((gap as u64).max(HISTORICAL_MIN_TURN_SECS));
            } else {
                total = total.saturating_add(HISTORICAL_RETURN_TURN_SECS);
            }
        }
    }
    total
}

/// 提取角色卡标签（顶层 `tags` 或 V3 `data.tags`，去重保序）。
pub fn extract_card_tags(raw: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let arr = raw
        .get("tags")
        .and_then(|v| v.as_array())
        .or_else(|| raw.pointer("/data/tags").and_then(|v| v.as_array()));
    if let Some(items) = arr {
        for it in items {
            if let Some(s) = it.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                if !out.iter().any(|e| e == s) {
                    out.push(s.to_string());
                }
            }
        }
    }
    out
}

fn count_embedded_worldbook_entries(raw: &Value) -> usize {
    let entries = raw
        .pointer("/character_book/entries")
        .or_else(|| raw.pointer("/data/character_book/entries"));
    match entries {
        Some(Value::Array(arr)) => arr.len(),
        Some(Value::Object(map)) => map.len(),
        _ => 0,
    }
}

fn count_greetings(raw: &Value) -> usize {
    let first = raw
        .get("first_mes")
        .and_then(|v| v.as_str())
        .or_else(|| raw.pointer("/data/first_mes").and_then(|v| v.as_str()))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|_| 1usize)
        .unwrap_or(0);
    let alts = raw
        .get("alternate_greetings")
        .and_then(|v| v.as_array())
        .or_else(|| {
            raw.pointer("/data/alternate_greetings")
                .and_then(|v| v.as_array())
        })
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .count()
        })
        .unwrap_or(0);
    first + alts
}

fn build_excerpt(clean: &str, max_chars: usize) -> String {
    let normalized = clean
        .replace(['\r', '\n'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut chars = normalized.chars();
    let truncated: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{truncated}…")
    } else {
        truncated
    }
}

#[derive(Default)]
struct SessionAgg {
    message_count: usize,
    assistant_chars: usize,
    user_chars: usize,
    storage_bytes: u64,
    last_excerpt: String,
    last_role: Option<String>,
}

/// 聚合单张角色卡的完整统计、游玩时长与各存档会话摘要。
pub fn compute_character_overview(
    db: &Db,
    character_id: &str,
    playtime_entry: &CharacterPlaytimeEntry,
    branch_meta: &BranchMetaService,
) -> Option<CharacterOverview> {
    let conn = db.read().ok()?;
    let data_raw_str: String = conn
        .query_row(
            "SELECT data_raw FROM characters WHERE id = ?1",
            params![character_id],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten()?;
    let data_raw: Value = serde_json::from_str(&data_raw_str).unwrap_or(Value::Null);
    let tags = extract_card_tags(&data_raw);
    let embedded_worldbook_entries = count_embedded_worldbook_entries(&data_raw);
    let greeting_count = count_greetings(&data_raw);

    // 1. 读取该角色全部会话（按最近活跃降序）
    let mut raw_sessions: Vec<(String, String, String, String)> = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT id, title, created_at, updated_at
         FROM sessions
         WHERE character_id = ?1
         ORDER BY updated_at DESC",
    ) {
        if let Ok(rows) = stmt.query_map(params![character_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        }) {
            for r in rows.flatten() {
                raw_sessions.push(r);
            }
        }
    }

    // 2. 单次扫描该角色全部消息：计算干净字数、角色/用户占比、字节体积、末句摘录与历史时间戳
    let mut agg_map: HashMap<String, SessionAgg> = HashMap::new();
    let mut hist_ts_map: HashMap<String, Vec<i64>> = HashMap::new();
    let mut total_assistant_chars: usize = 0;
    let mut total_user_chars: usize = 0;
    let mut total_assistant_msgs: usize = 0;
    let mut total_user_msgs: usize = 0;
    let mut total_bytes: u64 = 0;
    let mut latest_msg_time: Option<String> = None;

    if let Ok(mut stmt) = conn.prepare(
        "SELECT m.session_id,
                m.role,
                m.content,
                LENGTH(CAST(m.content AS BLOB)) + LENGTH(CAST(m.extra AS BLOB)),
                m.created_at
         FROM messages m
         INNER JOIN sessions s ON s.id = m.session_id
         WHERE s.character_id = ?1
         ORDER BY m.id ASC",
    ) {
        if let Ok(rows) = stmt.query_map(params![character_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?.max(0) as u64,
                r.get::<_, String>(4)?,
            ))
        }) {
            for (sid, role, content, bytes, created_at) in rows.flatten() {
                let agg = agg_map.entry(sid.clone()).or_default();
                agg.storage_bytes = agg.storage_bytes.saturating_add(bytes);
                total_bytes = total_bytes.saturating_add(bytes);

                if role != "user" && role != "assistant" {
                    continue;
                }
                let clean = strip_dirty_tags_for_reading(&content);
                let char_cnt = clean.chars().count();
                agg.message_count += 1;
                if role == "assistant" {
                    agg.assistant_chars += char_cnt;
                    total_assistant_chars += char_cnt;
                    total_assistant_msgs += 1;
                } else {
                    agg.user_chars += char_cnt;
                    total_user_chars += char_cnt;
                    total_user_msgs += 1;
                }
                if !clean.trim().is_empty() {
                    agg.last_excerpt = build_excerpt(&clean, 120);
                    agg.last_role = Some(role);
                }
                if let Some(ep) = parse_iso_epoch(&created_at) {
                    hist_ts_map.entry(sid).or_default().push(ep);
                }
                if latest_msg_time
                    .as_deref()
                    .is_none_or(|cur| created_at.as_str() > cur)
                {
                    latest_msg_time = Some(created_at);
                }
            }
        }
    }

    let estimated_playtime_seconds =
        estimate_historical_playtime_seconds(&hist_ts_map, playtime_entry.tracked_since_epoch);
    let tracked_playtime_seconds = playtime_entry.tracked_seconds;
    let playtime_seconds = tracked_playtime_seconds.saturating_add(estimated_playtime_seconds);

    let total_chars = total_assistant_chars + total_user_chars;
    let (assistant_ratio, user_ratio) = if total_chars == 0 {
        (0u8, 0u8)
    } else {
        let a = ((total_assistant_chars as f64 / total_chars as f64) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u8;
        (a, 100u8.saturating_sub(a))
    };

    let last_active_at = [
        raw_sessions.first().map(|s| s.3.as_str()),
        latest_msg_time.as_deref(),
        (!playtime_entry.updated_at.is_empty()).then_some(playtime_entry.updated_at.as_str()),
    ]
    .into_iter()
    .flatten()
    .max()
    .map(str::to_string);

    let sessions: Vec<CharacterSessionSummary> = raw_sessions
        .into_iter()
        .enumerate()
        .map(|(idx, (id, title, created_at, updated_at))| {
            let agg = agg_map.remove(&id).unwrap_or_default();
            let meta = branch_meta.get(&id);
            CharacterSessionSummary {
                id,
                title,
                created_at,
                updated_at,
                message_count: agg.message_count,
                char_count: agg.assistant_chars + agg.user_chars,
                assistant_chars: agg.assistant_chars,
                user_chars: agg.user_chars,
                storage_bytes: agg.storage_bytes,
                last_excerpt: agg.last_excerpt,
                last_role: agg.last_role,
                is_latest: idx == 0,
                parent_session_id: meta.parent_session_id,
                branch_label: meta.branch_label,
                starred: meta.starred,
            }
        })
        .collect();

    let session_count = sessions.len();
    Some(CharacterOverview {
        character_id: character_id.to_string(),
        tags,
        embedded_worldbook_entries,
        greeting_count,
        stats: CharacterOverviewStats {
            playtime_seconds,
            tracked_playtime_seconds,
            estimated_playtime_seconds,
            total_chars,
            assistant_chars: total_assistant_chars,
            user_chars: total_user_chars,
            assistant_ratio,
            user_ratio,
            message_count: total_assistant_msgs + total_user_msgs,
            assistant_messages: total_assistant_msgs,
            user_messages: total_user_msgs,
            session_count,
            total_bytes,
            last_active_at,
        },
        sessions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::test_support::TempDataDir;
    use std::sync::Arc;

    #[test]
    fn playtime_hybrid_combines_historical_and_tracked_without_double_counting() {
        let dir = TempDataDir::new("char-playtime-hybrid");
        let mut svc = CharacterPlaytimeService::load(dir.path());

        let mut hist = HashMap::new();
        hist.insert("s1".to_string(), vec![1_000, 1_120, 1_300, 5_000]);
        // 无 cutoff 时全部走历史聚类：30 + 120 + 180 + 60 = 390 秒
        assert_eq!(estimate_historical_playtime_seconds(&hist, None), 390);
        // cutoff = 1_200 时仅前两条（1_000, 1_120）计入历史：30 + 120 = 150 秒
        assert_eq!(
            estimate_historical_playtime_seconds(&hist, Some(1_200)),
            150
        );

        let rec = svc.record("c1", Some("s1"), 95).unwrap();
        assert_eq!(rec.tracked_seconds, 95);
        assert!(rec.tracked_since_epoch.is_some());
        assert_eq!(rec.sessions.get("s1").copied(), Some(95));

        // 超过单次上限应被安全钳制为 180 秒
        let rec2 = svc.record("c1", Some("s1"), 9999).unwrap();
        assert_eq!(rec2.tracked_seconds, 275);

        // 重载后持久化完整保留
        let reloaded = CharacterPlaytimeService::load(dir.path());
        assert_eq!(reloaded.get("c1").tracked_seconds, 275);
    }

    #[test]
    fn compute_overview_aggregates_clean_chars_ratios_bytes_and_excerpts() {
        let dir = TempDataDir::new("char-overview-agg");
        let db = Arc::new(Db::open(&dir.join("kedai.db"), dir.path()).unwrap());
        let raw = serde_json::json!({
            "name": "塞壬",
            "first_mes": "你好，海风很轻。",
            "alternate_greetings": ["暴风雨夜的初遇"],
            "tags": ["奇幻", "深海"],
            "character_book": { "entries": [{ "content": "设定1" }, { "content": "设定2" }] }
        });
        db.write()
            .execute(
                "INSERT INTO characters (id, name, chara_name, description, file_path, data_raw, created_at)
                 VALUES ('c1', 'siren', '塞壬', '海之歌者', 'c1.json', ?1, '2026-12-01T00:00:00Z')",
                params![raw.to_string()],
            )
            .unwrap();
        db.write()
            .execute(
                "INSERT INTO sessions (id, character_id, title, created_at, updated_at)
                 VALUES ('s1', 'c1', '初见线', '2026-12-06T15:00:00Z', '2026-12-06T15:10:00Z')",
                [],
            )
            .unwrap();
        db.write()
            .execute(
                "INSERT INTO messages (session_id, role, content, extra, created_at) VALUES
                 ('s1', 'user', '你好呀', '{}', '2026-12-06T15:01:00Z'),
                 ('s1', 'assistant', '<think>构思中</think>潮汐退去后的礁石闪着微光。<UpdateVariable>_.set(\"a\",1)</UpdateVariable>', '{}', '2026-12-06T15:03:00Z')",
                [],
            )
            .unwrap();

        let branch_meta = BranchMetaService::load(dir.path());
        let playtime = CharacterPlaytimeEntry::default();
        let ov = compute_character_overview(&db, "c1", &playtime, &branch_meta).unwrap();

        assert_eq!(ov.tags, vec!["奇幻", "深海"]);
        assert_eq!(ov.embedded_worldbook_entries, 2);
        assert_eq!(ov.greeting_count, 2);
        assert_eq!(ov.stats.message_count, 2);
        assert_eq!(ov.stats.user_chars, 3);
        assert_eq!(
            ov.stats.assistant_chars,
            "潮汐退去后的礁石闪着微光。".chars().count()
        );
        assert!(ov.stats.assistant_ratio > ov.stats.user_ratio);
        assert_eq!(ov.stats.assistant_ratio + ov.stats.user_ratio, 100);
        assert_eq!(ov.stats.playtime_seconds, 150); // 30s base + 120s gap
        assert_eq!(ov.sessions.len(), 1);
        assert!(ov.sessions[0].is_latest);
        assert_eq!(ov.sessions[0].last_excerpt, "潮汐退去后的礁石闪着微光。");
        assert!(ov.sessions[0].storage_bytes > 0);
    }
}
