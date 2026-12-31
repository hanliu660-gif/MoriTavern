// 与摘要快照同生效的本地出处。分段独立于模型分块，索引不复制聊天正文。
use super::{
    db_error, latest, row_to_message, store, CompactionSource, MessageRecord, SessionService,
};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const STALE: &str = "原文、角色或摘要已变化，已取消本次压缩，请刷新重试";

#[derive(Serialize, Deserialize)]
struct Span {
    first: i64,
    last: i64,
    len: usize,
    version: [u8; 32],
    dialogue: Vec<i64>,
}

fn version(rows: &[MessageRecord]) -> [u8; 32] {
    let mut hash = Sha256::new();
    for row in rows {
        hash.update(row.id.to_le_bytes());
        for value in [&row.role, &row.content, &row.extra.to_string()] {
            hash.update((value.len() as u64).to_le_bytes());
            hash.update(value.as_bytes());
        }
    }
    hash.finalize().into()
}

fn ranges(mut rows: &[MessageRecord]) -> Vec<&[MessageRecord]> {
    let mut parts = Vec::new();
    while !rows.is_empty() {
        let mut size = 0;
        let mut end = 0;
        for m in rows.iter().take(32) {
            size += m.content.len();
            if end > 0 && size > 18_000 {
                break;
            }
            end += 1;
        }
        if end > 1
            && end < rows.len()
            && rows[end - 1].role == "user"
            && rows[end].role == "assistant"
        {
            end -= 1;
        }
        parts.push(&rows[..end]);
        rows = &rows[end..];
    }
    parts
}

fn visible(m: &MessageRecord) -> bool {
    m.role == "assistant"
        && crate::services::compaction_prefs::is_public_history(&m.extra)
        && ![
            "is_system",
            "reasoning",
            "thinking",
            "speaker_character_id",
            "speaker_name",
            "speaker_avatar",
        ]
        .iter()
        .any(|key| m.extra.get(key).is_some_and(|v| !v.is_null() && v != false))
}

impl SessionService {
    /// 建索引前不持有写锁。最后在同一事务重新逐条核查来源，不接受半成品。
    pub(crate) fn commit_story(
        &self,
        sid: &str,
        source: &CompactionSource,
        cutoff: i64,
        replacement: Option<(&str, &str)>,
        mut report: impl FnMut(&'static str, usize, usize),
    ) -> Result<usize, String> {
        let owner = source.character_id.as_deref().ok_or(STALE)?;
        let base = source.previous.as_ref().map_or(0, |s| s.upto_message_id);
        if cutoff <= 0
            || (replacement.is_some() && cutoff <= base)
            || (replacement.is_none() && cutoff != base)
        {
            return Err(STALE.into());
        }
        let end = source.history.partition_point(|m| m.id <= cutoff);
        let prefix = &source.history[..end];
        if prefix.last().map(|m| m.id) != Some(cutoff) || prefix.iter().any(|m| m.session_id != sid)
        {
            return Err(STALE.into());
        }
        let parts = ranges(prefix);
        let total = parts.len();
        report("indexing", 0, total);
        let mut spans = Vec::with_capacity(total);
        for group in parts {
            spans.push(Span {
                first: group[0].id,
                last: group[group.len() - 1].id,
                len: group.len(),
                version: version(group),
                dialogue: group.iter().filter(|m| visible(m)).map(|m| m.id).collect(),
            });
            report("indexing", spans.len(), total);
        }
        let payload = serde_json::to_string(&spans).map_err(|_| "无法建立出处索引")?;
        report("checking", 0, total);
        let mut conn = self.db.write();
        let tx = conn.transaction().map_err(db_error)?;
        if latest(&tx, sid, None).map_err(db_error)? != source.previous
            || !tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1 AND character_id=?2)",
                    params![sid, owner],
                    |r| r.get::<_, bool>(0),
                )
                .map_err(db_error)?
        {
            return Err(STALE.into());
        }
        {
            let mut stmt = tx
                .prepare(
                    "SELECT id, session_id, role, content, extra, created_at FROM messages
                WHERE session_id=?1 AND id<=?2 ORDER BY id",
                )
                .map_err(db_error)?;
            let mut rows = stmt
                .query_map(params![sid, cutoff], row_to_message)
                .map_err(db_error)?;
            for (n, span) in spans.iter().enumerate() {
                let group = rows
                    .by_ref()
                    .take(span.len)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(db_error)?;
                if group.len() != span.len || version(&group) != span.version {
                    return Err(STALE.into());
                }
                report("checking", n + 1, total);
            }
            if rows.next().is_some() {
                return Err(STALE.into());
            }
        }
        let undo_after: Option<i64> = if let Some((summary, model)) = replacement {
            store(&tx, sid, cutoff, summary, model).map_err(db_error)?;
            None
        } else {
            let exists = tx.query_row("SELECT EXISTS(SELECT 1 FROM story_sources WHERE session_id=?1 AND upto_message_id=?2 AND character_id=?3 AND spans=?4)",
                params![sid,cutoff,owner,&payload],|r|r.get::<_,bool>(0)).map_err(db_error)?;
            if exists {
                return Ok(0);
            }
            Some(tx.query_row("SELECT COALESCE(MAX(id),0) FROM compaction_revisions WHERE session_id=?1 AND upto_message_id=?2",
                params![sid,cutoff],|r|r.get(0)).map_err(db_error)?)
        };
        tx.execute("INSERT OR REPLACE INTO story_sources(session_id, upto_message_id, character_id, spans, undo_after)
                    VALUES (?1,?2,?3,?4,?5)",params![sid,cutoff,owner,payload,undo_after]).map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        Ok(total)
    }
}

// 仅将整条、明确署名的直接对白作为旧时引文。叙述、思考、转述和夹带标记不回注。
fn speech<'a>(message: &'a MessageRecord, name: &str) -> Option<&'a str> {
    if !visible(message)
        || name.trim().is_empty()
        || message.content.chars().count() > 240
        || message.content.contains(['<', '>', '{', '}', '\n', '\r'])
    {
        return None;
    }
    let line = message
        .content
        .trim()
        .strip_prefix(name)?
        .trim_start()
        .strip_prefix(['：', ':'])?
        .trim();
    let inside = [('「', '」'), ('“', '”'), ('『', '』'), ('"', '"')]
        .into_iter()
        .find_map(|(l, r)| line.strip_prefix(l)?.strip_suffix(r))?;
    if inside.contains(['「', '」', '“', '”', '『', '』', '"']) {
        return None;
    }
    // 署名和外层引号并不足以证明是直接对白。遇到明显的舞台提示、心声
    // 或转述时舍弃整行，不从中截取片段，也不把它当作对旧事实的更正。
    if inside.trim().is_empty()
        || inside.contains([
            '（', '）', '(', ')', '【', '】', '[', ']', '*', '‘', '’', '：', ':',
        ])
        || [
            "心想",
            "暗想",
            "心里想",
            "心中想",
            "心声",
            "内心",
            "独白",
            "旁白",
            "转述",
            "听闻",
            "据传",
            "传闻",
            "据悉",
            "告诉我",
            "提到",
            "声称",
            "表示",
        ]
        .iter()
        .any(|marker| inside.contains(marker))
        || inside.match_indices('说').any(|(i, _)| {
            // 只放行分句开头明确为本人的“我说/我再说”，避免误收“他对我说”。
            let lead = inside[..i]
                .rsplit(['，', '。', '！', '？', '；', ','])
                .next()
                .unwrap_or("")
                .trim();
            !matches!(lead, "我" | "我再")
        })
    {
        return None;
    }
    Some(inside)
}

// 明确改约、改名或变更时，相同主语只保留最晚一条。其余引文不推断为当前事实。
fn subject(text: &str) -> Option<&str> {
    [
        "改为",
        "改成",
        "变为",
        "换成",
        "取消",
        "作废",
        "不再是",
        "现在是",
        "原来是",
        "是",
        "为",
    ]
    .iter()
    .filter_map(|sep| text.split_once(sep).map(|(s, _)| s.trim()))
    .filter(|s| (2..=24).contains(&s.chars().count()))
    .min_by_key(|s| s.len())
}

impl SessionService {
    /// 先限定当前角色、快照和原文版本，再查找话题。无可靠出处时保持原请求。
    pub(crate) fn story_excerpt(
        &self,
        sid: &str,
        owner: &str,
        name: &str,
        cutoff: i64,
        history: &[MessageRecord],
        query: &str,
    ) -> Option<String> {
        let query = query.trim();
        if !(3..=512).contains(&query.chars().count())
            || history.iter().any(|m| {
                m.session_id != sid
                    || ["speaker_character_id", "speaker_name", "speaker_avatar"]
                        .iter()
                        .any(|k| m.extra.get(k).is_some())
            })
        {
            return None;
        }
        let encoded: String = self
            .db
            .read()
            .ok()?
            .query_row(
                "SELECT x.spans FROM story_sources x JOIN sessions s ON s.id=x.session_id
             JOIN characters c ON c.id=s.character_id
             WHERE x.session_id=?1 AND x.upto_message_id=?2 AND x.character_id=?3
               AND s.character_id=?3 AND c.chara_name=?4",
                params![sid, cutoff, owner, name],
                |r| r.get(0),
            )
            .optional()
            .ok()??;
        let spans: Vec<Span> = serde_json::from_str(&encoded).ok()?;
        let end = history.partition_point(|m| m.id <= cutoff);
        if end == 0 || history[end - 1].id != cutoff {
            return None;
        }
        let mut upper = end;
        let mut seen = std::collections::HashSet::new();
        let mut best = None;
        let mut best_score = 0;
        let terms: std::collections::HashSet<_> = query
            .chars()
            .collect::<Vec<_>>()
            .windows(3)
            .filter(|g| g.iter().all(|c| c.is_alphanumeric()))
            .map(|g| [g[0], g[1], g[2]])
            .collect();
        if terms.is_empty() {
            return None;
        }
        for span in spans.iter().rev() {
            let start = upper.checked_sub(span.len)?;
            let rows = &history[start..upper];
            if rows.first()?.id != span.first
                || rows.last()?.id != span.last
                || version(rows) != span.version
            {
                return None;
            }
            upper = start;
            for id in span.dialogue.iter().rev() {
                let row = &rows[rows.binary_search_by_key(id, |m| m.id).ok()?];
                let Some(text) = speech(row, name) else {
                    continue;
                };
                if let Some(key) = subject(text) {
                    if !seen.insert(key) {
                        continue;
                    }
                    // 近期原文已覆盖这个话题时优先近期。最后一条用户问题本身除外。
                    if history[end..]
                        .iter()
                        .rev()
                        .skip_while(|m| m.role == "user" && m.content.trim() == query)
                        .any(|m| m.content.contains(key))
                    {
                        continue;
                    }
                }
                let score = text
                    .chars()
                    .collect::<Vec<_>>()
                    .windows(3)
                    .filter(|g| terms.contains(&[g[0], g[1], g[2]]))
                    .map(|g| [g[0], g[1], g[2]])
                    .collect::<std::collections::HashSet<_>>()
                    .len();
                if score > best_score {
                    best_score = score;
                    best=Some(format!("以下仅为过去说过的话，后续更正优先，不能据此推断当前状态。第 {}–{} 条，来源消息 ID {}。\n{}",
                        start+1, start+span.len, row.id, row.content.trim()));
                }
            }
        }
        if upper != 0 {
            return None;
        }
        best
    }
}
