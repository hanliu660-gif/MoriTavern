use super::SessionService;
use crate::models::mvu_archive::smaller_extra;
use rusqlite::{params, Connection, Transaction, TransactionBehavior};

fn archive(
    tx: &Transaction<'_>,
    sid: &str,
    keep: usize,
    latest_id: i64,
    apply: bool,
) -> rusqlite::Result<(usize, usize)> {
    let messages = tx
        .prepare("SELECT id,role='assistant' FROM messages WHERE session_id=?1 ORDER BY id")?
        .query_map([sid], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, bool>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if messages.last().map(|row| row.0) != Some(latest_id) {
        return Err(rusqlite::Error::QueryReturnedNoRows);
    }
    let last_assistant = messages.iter().rposition(|row| row.1);
    let mut read = tx.prepare("SELECT extra FROM messages WHERE session_id=?1 AND id=?2")?;
    let mut write = tx.prepare("UPDATE messages SET extra=?1 WHERE session_id=?2 AND id=?3")?;
    let mut count = 0;
    let mut saved = 0;
    let end = messages.len().saturating_sub(keep.max(1));
    for (floor, &(id, assistant)) in messages[..end].iter().enumerate() {
        if !assistant || floor % 50 == 0 || Some(floor) == last_assistant {
            continue;
        }
        let raw: String = read.query_row(params![sid, id], |r| r.get(0))?;
        if let Some(next) = smaller_extra(&raw)? {
            if apply && write.execute(params![next, sid, id])? != 1 {
                return Err(rusqlite::Error::QueryReturnedNoRows);
            }
            count += 1;
            saved += raw.len() - next.len();
        }
    }
    Ok((count, saved))
}

impl SessionService {
    /// 预览和执行分别使用一致的会话视图，执行时重新检查尾楼。只修改消息存储表示。
    pub(crate) fn compact_mvu(
        &self,
        session_id: &str,
        keep: usize,
        latest_id: i64,
        apply: bool,
    ) -> Result<(usize, usize), String> {
        let run = |db: &Connection| -> rusqlite::Result<_> {
            let mode = if apply {
                TransactionBehavior::Immediate
            } else {
                TransactionBehavior::Deferred
            };
            let tx = Transaction::new_unchecked(db, mode)?;
            let result = archive(&tx, session_id, keep, latest_id, apply)?;
            tx.commit()?;
            Ok(result)
        };
        if apply {
            run(&self.db.write())
        } else {
            let db = self.db.read()?;
            run(&db)
        }
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => "会话已变化，请重新预览。".to_owned(),
            _ => "无法完整核对历史变量，未整理任何消息。".to_owned(),
        })
    }
}
