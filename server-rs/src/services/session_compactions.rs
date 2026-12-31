// 摘要的读取、条件写入与同截止点撤销。网络请求期间不持有数据库锁。
use super::{now_iso, row_to_message, CompactionRecord, MessageRecord, SessionService};
use rusqlite::{params, Connection, OptionalExtension, Row};

#[path = "session_story.rs"]
mod story;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CompactionRollback {
    Empty,
    IndexOnly,
    Summary,
}

pub(crate) struct CompactionSource {
    pub character_id: Option<String>,
    pub indexed: bool,
    pub history: Vec<MessageRecord>,
    pub previous: Option<CompactionRecord>,
}

fn record(row: &Row<'_>) -> rusqlite::Result<CompactionRecord> {
    Ok(CompactionRecord {
        upto_message_id: row.get(0)?,
        summary: row.get(1)?,
        model: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
        created_at: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
    })
}

pub(super) fn latest(
    conn: &Connection,
    sid: &str,
    before: Option<i64>,
) -> rusqlite::Result<Option<CompactionRecord>> {
    conn.query_row(
        "SELECT upto_message_id, summary, model, created_at FROM session_compactions
         WHERE session_id = ?1 AND (?2 IS NULL OR upto_message_id < ?2)
         ORDER BY upto_message_id DESC LIMIT 1",
        params![sid, before],
        record,
    )
    .optional()
}

fn store(
    conn: &Connection,
    sid: &str,
    upto: i64,
    summary: &str,
    model: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO compaction_revisions (session_id, upto_message_id, summary, model, created_at)
         SELECT session_id, upto_message_id, summary, model, created_at FROM session_compactions
         WHERE session_id = ?1 AND upto_message_id = ?2 AND (summary <> ?3 OR model <> ?4)",
        params![sid, upto, summary, model],
    )?;
    conn.execute(
        "INSERT INTO session_compactions (session_id, upto_message_id, summary, model, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT(session_id, upto_message_id) DO UPDATE SET
         summary = excluded.summary, model = excluded.model, created_at = excluded.created_at",
        params![sid, upto, summary, model, now_iso()],
    )?;
    conn.execute(
        "DELETE FROM session_compactions WHERE session_id = ?1 AND upto_message_id NOT IN
         (SELECT upto_message_id FROM session_compactions WHERE session_id = ?1 ORDER BY upto_message_id DESC LIMIT 20)", [sid],
    )?;
    conn.execute(
        "DELETE FROM compaction_revisions WHERE session_id = ?1 AND id NOT IN
         (SELECT id FROM compaction_revisions WHERE session_id = ?1 ORDER BY id DESC LIMIT 20)",
        [sid],
    )?;
    Ok(())
}

fn db_error(e: rusqlite::Error) -> String {
    format!("读写压缩快照失败: {e}")
}

impl SessionService {
    /// 原文和摘要必须来自同一个读快照。重生成仅选取锚点前有效的最近摘要。
    pub(crate) fn compaction_source(
        &self,
        sid: &str,
        before: Option<i64>,
    ) -> Result<CompactionSource, String> {
        let mut conn = self.db.read()?;
        let tx = conn.transaction().map_err(db_error)?;
        let history = tx
            .prepare_cached(
                "SELECT id, session_id, role, content, extra, created_at FROM messages
             WHERE session_id = ?1 AND (?2 IS NULL OR id < ?2) ORDER BY id",
            )
            .map_err(db_error)?
            .query_map(params![sid, before], row_to_message)
            .map_err(db_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_error)?;
        let previous = latest(&tx, sid, before).map_err(db_error)?;
        let character_id = tx
            .query_row(
                "SELECT character_id FROM sessions WHERE id = ?1",
                [sid],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_error)?;
        let indexed = if let Some(prev) = &previous {
            tx.query_row("SELECT EXISTS(SELECT 1 FROM story_sources WHERE session_id=?1 AND upto_message_id=?2)",
                params![sid, prev.upto_message_id], |r|r.get(0)).map_err(db_error)?
        } else {
            false
        };
        tx.commit().map_err(db_error)?;
        Ok(CompactionSource {
            history,
            previous,
            character_id,
            indexed,
        })
    }

    pub fn save_compaction(
        &self,
        sid: &str,
        upto: i64,
        summary: &str,
        model: &str,
    ) -> Result<(), String> {
        let mut conn = self.db.write();
        let tx = conn.transaction().map_err(db_error)?;
        store(&tx, sid, upto, summary, model).map_err(db_error)?;
        tx.commit().map_err(db_error)
    }

    /// 在写事务中校验基线摘要与待压缩的原文。可见性变化必须重算，尾部追加和展示属性不影响已读前缀。
    pub(crate) fn commit_compaction(
        &self,
        sid: &str,
        previous: Option<&CompactionRecord>,
        segment: &[MessageRecord],
        summary: &str,
        model: &str,
    ) -> Result<CompactionRecord, String> {
        let mut conn = self.db.write();
        let tx = conn.transaction().map_err(db_error)?;
        let stale = "生成期间原文或摘要已变更，已丢弃过期结果，请刷新后重试";
        if latest(&tx, sid, None).map_err(db_error)?.as_ref() != previous {
            return Err(stale.into());
        }
        let base = previous.map_or(0, |r| r.upto_message_id);
        let upto = segment.last().map_or(base, |m| m.id);
        if upto <= 0 || (!segment.is_empty() && upto <= base) {
            return Err(stale.into());
        }
        if !segment.is_empty() {
            let mut stmt = tx.prepare(
                "SELECT id, session_id, role, content, extra, created_at FROM messages WHERE session_id = ?1 AND id > ?2 AND id <= ?3 ORDER BY id",
            ).map_err(db_error)?;
            let mut rows = stmt.query(params![sid, base, upto]).map_err(db_error)?;
            for m in segment {
                let row = rows.next().map_err(db_error)?.ok_or(stale)?;
                use crate::services::compaction_prefs::is_public_history;
                let current = row_to_message(row).map_err(db_error)?;
                if current.id != m.id
                    || current.role != m.role
                    || current.content != m.content
                    || is_public_history(&current.extra) != is_public_history(&m.extra)
                {
                    return Err(stale.into());
                }
            }
            if rows.next().map_err(db_error)?.is_some() {
                return Err(stale.into());
            }
        }
        store(&tx, sid, upto, summary, model).map_err(db_error)?;
        let saved = latest(&tx, sid, None).map_err(db_error)?.ok_or(stale)?;
        tx.commit().map_err(db_error)?;
        Ok(saved)
    }

    fn compaction_rows(&self, sid: &str, sql: &str) -> Vec<CompactionRecord> {
        let Ok(conn) = self.db.read() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(sql) else {
            return Vec::new();
        };
        stmt.query_map([sid], record)
            .ok()
            .map(|rows| rows.flatten().collect())
            .unwrap_or_default()
    }

    pub fn list_compactions(&self, sid: &str) -> Vec<CompactionRecord> {
        self.compaction_rows(sid,
            "SELECT upto_message_id, summary, model, created_at, 1 AS current_version, 0 AS rev FROM session_compactions WHERE session_id = ?1
             UNION ALL SELECT upto_message_id, summary, model, created_at, 0, id FROM compaction_revisions WHERE session_id = ?1
             ORDER BY upto_message_id DESC, current_version DESC, rev DESC LIMIT 20")
    }

    pub fn compaction_edit_backups(&self, sid: &str) -> Vec<CompactionRecord> {
        self.compaction_rows(
            sid,
            "SELECT upto_message_id, summary, model, created_at FROM compaction_edit_backups
             WHERE session_id = ?1 ORDER BY id DESC LIMIT 20",
        )
    }

    pub fn rollback_latest_compaction(&self, sid: &str) -> Result<bool, String> {
        Ok(self.rollback_compaction_detail(sid)? != CompactionRollback::Empty)
    }

    pub(crate) fn rollback_compaction_detail(
        &self,
        sid: &str,
    ) -> Result<CompactionRollback, String> {
        let mut conn = self.db.write();
        let tx = conn.transaction().map_err(db_error)?;
        let Some(cur) = latest(&tx, sid, None).map_err(db_error)? else {
            return Ok(CompactionRollback::Empty);
        };
        let upto = cur.upto_message_id;
        let previous = tx
            .query_row(
                "SELECT upto_message_id, summary, model, created_at, id FROM compaction_revisions
             WHERE session_id = ?1 AND upto_message_id = ?2 ORDER BY id DESC LIMIT 1",
                params![sid, upto],
                |r| Ok((record(r)?, r.get::<_, i64>(4)?)),
            )
            .optional()
            .map_err(db_error)?;
        // 单独补索引也是一次可撤销操作。先撤销后续人工修订，再单独移除索引。
        let revision = previous.as_ref().map_or(0, |(_, id)| *id);
        if tx.execute("DELETE FROM story_sources WHERE session_id=?1 AND upto_message_id=?2 AND undo_after>=?3",
            params![sid, upto, revision]).map_err(db_error)? != 0 {
            tx.commit().map_err(db_error)?;
            return Ok(CompactionRollback::IndexOnly);
        }
        if let Some((old, id)) = previous {
            tx.execute(
                "UPDATE session_compactions SET summary = ?3, model = ?4, created_at = ?5
                WHERE session_id = ?1 AND upto_message_id = ?2",
                params![sid, upto, old.summary, old.model, old.created_at],
            )
            .map_err(db_error)?;
            tx.execute("DELETE FROM compaction_revisions WHERE id = ?1", [id])
                .map_err(db_error)?;
        } else {
            tx.execute(
                "DELETE FROM session_compactions WHERE session_id = ?1 AND upto_message_id = ?2",
                params![sid, upto],
            )
            .map_err(db_error)?;
        }
        tx.commit().map_err(db_error)?;
        Ok(CompactionRollback::Summary)
    }

    pub fn delete_compaction(&self, sid: &str) -> Result<(), String> {
        let mut conn = self.db.write();
        let tx = conn.transaction().map_err(db_error)?;
        tx.execute(
            "DELETE FROM session_compactions WHERE session_id = ?1",
            [sid],
        )
        .map_err(db_error)?;
        tx.execute(
            "DELETE FROM compaction_edit_backups WHERE session_id = ?1",
            [sid],
        )
        .map_err(db_error)?;
        tx.commit().map_err(db_error)
    }
}
