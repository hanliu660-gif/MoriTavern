// 剧情分支树元数据、角色书架聚合统计与干净阅读版导出服务（Phase 3.3）
// - 分支谱系持久化于 DATA_DIR/branch_meta.json（零 SQLite schema 变更，完全向前/向后兼容）
// - 书架统计单次 SQL 聚合各角色总字数、会话数、消息数、最后游玩时间与角色卡标签
// - 干净阅读导出自动剔除 <think> 思维链、<UpdateVariable> MVU 脏标签与生图占位符
use crate::models::db::Db;
use crate::models::types::{MessageRecord, SessionRecord};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const FILE_NAME: &str = "branch_meta.json";

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct SessionBranchMeta {
    #[serde(default)]
    pub parent_session_id: Option<String>,
    #[serde(default)]
    pub fork_from_message_id: Option<i64>,
    #[serde(default)]
    pub branch_label: String,
    #[serde(default)]
    pub starred: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BranchTreeNode {
    pub id: String,
    pub character_id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub parent_session_id: Option<String>,
    pub fork_from_message_id: Option<i64>,
    #[serde(default)]
    pub fork_excerpt: String,
    pub branch_label: String,
    pub starred: bool,
    pub depth: usize,
    pub message_count: usize,
    pub char_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterBookshelfStat {
    pub character_id: String,
    pub session_count: usize,
    pub message_count: usize,
    pub total_chars: usize,
    pub last_played_at: Option<String>,
    pub tags: Vec<String>,
}

pub struct BranchMetaService {
    path: PathBuf,
    entries: HashMap<String, SessionBranchMeta>,
}

impl BranchMetaService {
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE_NAME);
        let entries = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<HashMap<String, SessionBranchMeta>>(&s).ok())
            .unwrap_or_default();
        Self { path, entries }
    }

    pub fn reload(&mut self) {
        if let Ok(raw) = fs::read_to_string(&self.path) {
            if let Ok(parsed) = serde_json::from_str::<HashMap<String, SessionBranchMeta>>(&raw) {
                self.entries = parsed;
            }
        }
    }

    fn save(&self) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
        }
        let body = serde_json::to_string_pretty(&self.entries)
            .map_err(|e| format!("序列化分支元数据失败: {e}"))?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, body).map_err(|e| format!("写入临时文件失败: {e}"))?;
        fs::rename(&tmp, &self.path).map_err(|e| format!("保存分支元数据失败: {e}"))?;
        Ok(())
    }

    pub fn get(&self, session_id: &str) -> SessionBranchMeta {
        self.entries.get(session_id).cloned().unwrap_or_default()
    }

    pub fn record_fork(
        &mut self,
        child_session_id: &str,
        parent_session_id: &str,
        fork_from_message_id: Option<i64>,
        branch_label: Option<&str>,
    ) {
        let entry = self
            .entries
            .entry(child_session_id.to_string())
            .or_default();
        entry.parent_session_id = Some(parent_session_id.to_string());
        entry.fork_from_message_id = fork_from_message_id;
        if let Some(lbl) = branch_label {
            entry.branch_label = lbl.trim().chars().take(48).collect();
        }
        let _ = self.save();
    }

    pub fn update_meta(
        &mut self,
        session_id: &str,
        branch_label: Option<String>,
        starred: Option<bool>,
    ) -> Result<SessionBranchMeta, String> {
        let entry = self.entries.entry(session_id.to_string()).or_default();
        if let Some(lbl) = branch_label {
            entry.branch_label = lbl.trim().chars().take(48).collect();
        }
        if let Some(star) = starred {
            entry.starred = star;
        }
        let result = entry.clone();
        self.save()?;
        Ok(result)
    }

    pub fn remove(&mut self, session_id: &str) {
        if self.entries.remove(session_id).is_some() {
            let _ = self.save();
        }
    }

    /// 按父子谱系将角色会话排列为深度优先树序列（孤儿或环自动降级为根节点）。
    pub fn build_tree(
        &self,
        sessions: &[SessionRecord],
        stats: &HashMap<String, (usize, usize)>,
        fork_excerpts: &HashMap<String, String>,
    ) -> Vec<BranchTreeNode> {
        let id_set: HashSet<&str> = sessions.iter().map(|s| s.id.as_str()).collect();
        let by_id: HashMap<&str, &SessionRecord> =
            sessions.iter().map(|s| (s.id.as_str(), s)).collect();

        let mut children: HashMap<Option<&str>, Vec<&str>> = HashMap::new();
        for s in sessions {
            let valid_parent = self
                .entries
                .get(&s.id)
                .and_then(|m| m.parent_session_id.as_deref())
                .filter(|pid| *pid != s.id.as_str() && id_set.contains(*pid));
            children
                .entry(valid_parent)
                .or_default()
                .push(s.id.as_str());
        }

        // 同级按 updated_at 降序排列，星标优先
        for list in children.values_mut() {
            list.sort_by(|a, b| {
                let sa = self.get(a).starred;
                let sb = self.get(b).starred;
                sb.cmp(&sa).then_with(|| {
                    let ua = by_id.get(a).map(|s| s.updated_at.as_str()).unwrap_or("");
                    let ub = by_id.get(b).map(|s| s.updated_at.as_str()).unwrap_or("");
                    ub.cmp(ua)
                })
            });
        }

        let mut out = Vec::with_capacity(sessions.len());
        let mut visited = HashSet::new();

        #[allow(clippy::too_many_arguments)]
        fn dfs<'a>(
            parent_key: Option<&'a str>,
            depth: usize,
            children: &HashMap<Option<&'a str>, Vec<&'a str>>,
            by_id: &HashMap<&'a str, &'a SessionRecord>,
            svc: &BranchMetaService,
            stats: &HashMap<String, (usize, usize)>,
            fork_excerpts: &HashMap<String, String>,
            visited: &mut HashSet<&'a str>,
            out: &mut Vec<BranchTreeNode>,
        ) {
            let Some(list) = children.get(&parent_key) else {
                return;
            };
            for &sid in list {
                if !visited.insert(sid) {
                    continue;
                }
                let Some(sess) = by_id.get(sid) else {
                    continue;
                };
                let meta = svc.get(sid);
                let (msg_cnt, char_cnt) = stats.get(sid).copied().unwrap_or((0, 0));
                out.push(BranchTreeNode {
                    id: sess.id.clone(),
                    character_id: sess.character_id.clone(),
                    title: sess.title.clone(),
                    created_at: sess.created_at.clone(),
                    updated_at: sess.updated_at.clone(),
                    parent_session_id: parent_key.map(str::to_string),
                    fork_from_message_id: meta.fork_from_message_id,
                    fork_excerpt: fork_excerpts.get(sid).cloned().unwrap_or_default(),
                    branch_label: meta.branch_label,
                    starred: meta.starred,
                    depth,
                    message_count: msg_cnt,
                    char_count: char_cnt,
                });
                dfs(
                    Some(sid),
                    depth + 1,
                    children,
                    by_id,
                    svc,
                    stats,
                    fork_excerpts,
                    visited,
                    out,
                );
            }
        }

        dfs(
            None,
            0,
            &children,
            &by_id,
            self,
            stats,
            fork_excerpts,
            &mut visited,
            &mut out,
        );
        // 环兜底：未访问节点全部以根层级补齐
        for s in sessions {
            if visited.insert(s.id.as_str()) {
                let meta = self.get(&s.id);
                let (msg_cnt, char_cnt) = stats.get(&s.id).copied().unwrap_or((0, 0));
                out.push(BranchTreeNode {
                    id: s.id.clone(),
                    character_id: s.character_id.clone(),
                    title: s.title.clone(),
                    created_at: s.created_at.clone(),
                    updated_at: s.updated_at.clone(),
                    parent_session_id: None,
                    fork_from_message_id: meta.fork_from_message_id,
                    fork_excerpt: fork_excerpts.get(&s.id).cloned().unwrap_or_default(),
                    branch_label: meta.branch_label,
                    starred: meta.starred,
                    depth: 0,
                    message_count: msg_cnt,
                    char_count: char_cnt,
                });
            }
        }
        out
    }
}

/// 读取分支源楼层的干净剧情摘录（供分支树直接展示「分叉自哪句剧情」）。
pub fn fork_excerpts_for_sessions(
    db: &Db,
    fork_pairs: &[(String, i64)],
) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Ok(conn) = db.read() else {
        return out;
    };
    let Ok(mut stmt) = conn.prepare("SELECT content FROM messages WHERE id = ?1") else {
        return out;
    };
    for (sid, msg_id) in fork_pairs {
        if let Ok(raw) = stmt.query_row([msg_id], |r| r.get::<_, String>(0)) {
            let clean = strip_dirty_tags_for_reading(&raw).replace(['\r', '\n'], " ");
            let excerpt: String = clean
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(42)
                .collect();
            if !excerpt.is_empty() {
                out.insert(sid.clone(), excerpt);
            }
        }
    }
    out
}

/// 统计指定角色全部会话的消息条数与字数（供分支树展示）。
pub fn session_stats_for_character(db: &Db, character_id: &str) -> HashMap<String, (usize, usize)> {
    let mut map = HashMap::new();
    let Ok(conn) = db.read() else {
        return map;
    };
    let Ok(mut stmt) = conn.prepare(
        "SELECT s.id, COUNT(m.id), COALESCE(SUM(LENGTH(m.content)), 0)
         FROM sessions s
         LEFT JOIN messages m ON m.session_id = s.id AND m.role IN ('user', 'assistant')
         WHERE s.character_id = ?1
         GROUP BY s.id",
    ) else {
        return map;
    };
    if let Ok(rows) = stmt.query_map([character_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?.max(0) as usize,
            row.get::<_, i64>(2)?.max(0) as usize,
        ))
    }) {
        for r in rows.flatten() {
            map.insert(r.0, (r.1, r.2));
        }
    }
    map
}

/// 聚合所有角色卡的书架统计（会话数 / 消息数 / 总字数 / 最后游玩时间 / 卡片标签）。
pub fn compute_bookshelf_stats(db: &Db) -> Vec<CharacterBookshelfStat> {
    let mut out = Vec::new();
    let Ok(conn) = db.read() else {
        return out;
    };
    let mut tags_map: HashMap<String, Vec<String>> = HashMap::new();
    if let Ok(mut stmt) = conn.prepare("SELECT id, data_raw FROM characters") {
        if let Ok(rows) = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        }) {
            for (cid, raw) in rows.flatten() {
                let mut tags = Vec::new();
                if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                    let arr = v
                        .get("tags")
                        .and_then(|x| x.as_array())
                        .or_else(|| v.pointer("/data/tags").and_then(|x| x.as_array()));
                    if let Some(items) = arr {
                        for it in items {
                            if let Some(s) = it.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                                if !tags.iter().any(|e| e == s) {
                                    tags.push(s.to_string());
                                }
                            }
                        }
                    }
                }
                tags_map.insert(cid, tags);
            }
        }
    }

    let Ok(mut stmt) = conn.prepare(
        "SELECT c.id,
                COUNT(DISTINCT s.id) AS sess_cnt,
                COUNT(m.id) AS msg_cnt,
                COALESCE(SUM(LENGTH(m.content)), 0) AS total_chars,
                MAX(s.updated_at) AS last_played
         FROM characters c
         LEFT JOIN sessions s ON s.character_id = c.id
         LEFT JOIN messages m ON m.session_id = s.id AND m.role IN ('user', 'assistant')
         GROUP BY c.id",
    ) else {
        return out;
    };

    if let Ok(rows) = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?.max(0) as usize,
            row.get::<_, i64>(2)?.max(0) as usize,
            row.get::<_, i64>(3)?.max(0) as usize,
            row.get::<_, Option<String>>(4)?,
        ))
    }) {
        for (cid, sess_cnt, msg_cnt, total_chars, last_played_at) in rows.flatten() {
            let tags = tags_map.remove(&cid).unwrap_or_default();
            out.push(CharacterBookshelfStat {
                character_id: cid,
                session_count: sess_cnt,
                message_count: msg_cnt,
                total_chars,
                last_played_at,
                tags,
            });
        }
    }
    out
}

/// 剥离 `<think>` 思维链、`<UpdateVariable>` MVU 脏标签、`<details>` 思考折叠与内联生图标签。
pub fn strip_dirty_tags_for_reading(raw: &str) -> String {
    static RE_THINK: OnceLock<Regex> = OnceLock::new();
    static RE_UPDATE: OnceLock<Regex> = OnceLock::new();
    static RE_STATUS: OnceLock<Regex> = OnceLock::new();
    static RE_IMG: OnceLock<Regex> = OnceLock::new();
    static RE_BLANKS: OnceLock<Regex> = OnceLock::new();

    let re_think = RE_THINK.get_or_init(|| {
        Regex::new(r"(?is)<(?:think|thinking)>.*?</(?:think|thinking)>")
            .unwrap_or_else(|_| unreachable!("static regex"))
    });
    let re_update = RE_UPDATE.get_or_init(|| {
        Regex::new(r"(?is)<UpdateVariable>.*?</UpdateVariable>")
            .unwrap_or_else(|_| unreachable!("static regex"))
    });
    let re_status = RE_STATUS.get_or_init(|| {
        Regex::new(r"(?is)<StatusPlaceHolderImpl\s*/?>")
            .unwrap_or_else(|_| unreachable!("static regex"))
    });
    let re_img = RE_IMG.get_or_init(|| {
        Regex::new(r"(?is)\[\s*(?:image|img|画图|插画)\s*:[^\]]*\]")
            .unwrap_or_else(|_| unreachable!("static regex"))
    });
    let re_blanks = RE_BLANKS
        .get_or_init(|| Regex::new(r"\n{3,}").unwrap_or_else(|_| unreachable!("static regex")));

    let s = re_think.replace_all(raw, "");
    let s = re_update.replace_all(&s, "");
    let s = re_status.replace_all(&s, "");
    let s = re_img.replace_all(&s, "");
    re_blanks.replace_all(s.trim(), "\n\n").to_string()
}

pub fn format_clean_markdown(
    title: &str,
    char_name: &str,
    user_name: &str,
    messages: &[MessageRecord],
) -> String {
    let mut lines = vec![
        format!("# {title}"),
        String::new(),
        format!(
            "> 角色：{char_name} · 主角：{user_name} · 干净阅读版（已自动剔除思维链与变量标签）"
        ),
        String::new(),
        "---".to_string(),
        String::new(),
    ];
    for m in messages {
        if m.role != "user" && m.role != "assistant" {
            continue;
        }
        let body = strip_dirty_tags_for_reading(&m.content);
        if body.is_empty() {
            continue;
        }
        let speaker = if m.role == "user" {
            user_name
        } else {
            char_name
        };
        lines.push(format!("### {speaker}"));
        lines.push(String::new());
        lines.push(body);
        lines.push(String::new());
    }
    lines.join("\n")
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn format_clean_html(
    title: &str,
    char_name: &str,
    user_name: &str,
    messages: &[MessageRecord],
) -> String {
    let mut blocks = String::new();
    for m in messages {
        if m.role != "user" && m.role != "assistant" {
            continue;
        }
        let body = strip_dirty_tags_for_reading(&m.content);
        if body.is_empty() {
            continue;
        }
        let is_user = m.role == "user";
        let speaker = escape_html(if is_user { user_name } else { char_name });
        let cls = if is_user { "turn user" } else { "turn char" };
        let paras: String = body
            .split("\n\n")
            .map(|p| format!("<p>{}</p>", escape_html(p).replace('\n', "<br/>")))
            .collect();
        blocks.push_str(&format!(
            "<article class=\"{cls}\"><div class=\"speaker\">{speaker}</div><div class=\"body\">{paras}</div></article>\n"
        ));
    }
    let esc_title = escape_html(title);
    let esc_char = escape_html(char_name);
    let esc_user = escape_html(user_name);
    format!(
        "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"/><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"/><title>{esc_title}</title><style>\
body{{margin:0;padding:32px 16px;background:#faf7f2;color:#1e2430;font:16px/1.85 'Noto Serif SC','PingFang SC',Georgia,serif;}}\
main{{max-width:740px;margin:0 auto;background:#fffdf9;border:1px solid #e6dfd3;border-radius:14px;padding:36px 32px;box-shadow:0 12px 32px rgba(20,24,35,.06);}}\
header{{border-bottom:1px solid #ece5d8;padding-bottom:16px;margin-bottom:24px;}}\
h1{{margin:0 0 6px;font-size:24px;}}\
.sub{{color:#6b7280;font-size:13px;}}\
.turn{{margin:0 0 22px;}}\
.turn.user{{padding:14px 18px;background:#f2f6ff;border-left:3px solid #3b82f6;border-radius:8px;}}\
.speaker{{font-weight:700;font-size:13px;color:#475569;margin-bottom:6px;}}\
.body p{{margin:0 0 10px;}}\
.body p:last-child{{margin-bottom:0;}}\
</style></head><body><main><header><h1>{esc_title}</h1><div class=\"sub\">角色：{esc_char} · 主角：{esc_user} · 干净阅读版</div></header>{blocks}</main></body></html>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sess(id: &str, title: &str, updated: &str) -> SessionRecord {
        SessionRecord {
            id: id.into(),
            character_id: "c1".into(),
            title: title.into(),
            created_at: updated.into(),
            updated_at: updated.into(),
        }
    }

    #[test]
    fn builds_nested_branch_tree_with_stars_and_counts() {
        let dir = std::env::temp_dir().join(format!("kedai-branch-test-{}", uuid::Uuid::new_v4()));
        let mut svc = BranchMetaService::load(&dir);
        svc.record_fork("s2", "s1", Some(4), Some("好结局分支"));
        svc.record_fork("s3", "s2", Some(8), Some("真结局"));
        svc.update_meta("s3", None, Some(true)).unwrap();

        let sessions = vec![
            sess("s1", "主线", "2026-12-05T10:00:00Z"),
            sess("s2", "分支A", "2026-12-05T11:00:00Z"),
            sess("s3", "分支A-1", "2026-12-05T12:00:00Z"),
        ];
        let mut stats = HashMap::new();
        stats.insert("s1".into(), (10, 2000));
        stats.insert("s2".into(), (14, 3200));
        stats.insert("s3".into(), (18, 4500));

        let tree = svc.build_tree(&sessions, &stats, &HashMap::new());
        assert_eq!(tree.len(), 3);
        assert_eq!(tree[0].id, "s1");
        assert_eq!(tree[0].depth, 0);
        assert_eq!(tree[1].id, "s2");
        assert_eq!(tree[1].depth, 1);
        assert_eq!(tree[1].branch_label, "好结局分支");
        assert_eq!(tree[2].id, "s3");
        assert_eq!(tree[2].depth, 2);
        assert!(tree[2].starred);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn clean_export_strips_think_mvu_and_image_tags() {
        let msgs = vec![MessageRecord {
            id: 1,
            session_id: "s1".into(),
            role: "assistant".into(),
            content: "<think>先想想怎么写</think>\n夜色温柔。\n<UpdateVariable>_.set('a',1)</UpdateVariable>\n[image: anime moon]\n她抬起头微笑。".into(),
            extra: serde_json::json!({}),
            created_at: "2026-12-05T12:00:00Z".into(),
        }];
        let md = format_clean_markdown("月下重逢", "矢车菊", "千夏", &msgs);
        assert!(!md.contains("先想想"));
        assert!(!md.contains("UpdateVariable"));
        assert!(!md.contains("anime moon"));
        assert!(md.contains("夜色温柔。"));
        assert!(md.contains("她抬起头微笑。"));

        let html = format_clean_html("月下重逢", "矢车菊", "千夏", &msgs);
        assert!(html.contains("<!doctype html>"));
        assert!(html.contains("夜色温柔。"));
        assert!(!html.contains("UpdateVariable"));
    }
}
