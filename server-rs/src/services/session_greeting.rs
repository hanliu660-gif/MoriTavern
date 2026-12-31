//! 只允许原地替换尚未开始的故事。保护正文、编辑和开场分支不被客户端或卡片覆盖。
use super::{message_scope_cleanup_sql, now_iso, SessionService};
use crate::models::types::CharacterRecord;
use crate::parsing::assistant::AssistantVars;
use rusqlite::{params, OptionalExtension, Transaction};
use serde_json::{json, Value};

pub(crate) struct GreetingTarget<'a> {
    pub session_id: &'a str,
    pub character: &'a CharacterRecord,
    pub greetings: &'a [String],
    pub index: usize,
    pub expected_count: Option<usize>,
    pub expected_last: Option<i64>,
}

#[derive(Debug)]
pub(crate) enum GreetingError {
    Missing,
    Changed,
    Invalid,
    Db(String),
}
impl From<rusqlite::Error> for GreetingError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Db(e.to_string())
    }
}

fn clear_in(tx: &Transaction<'_>, session_id: &str) -> rusqlite::Result<()> {
    tx.execute(&message_scope_cleanup_sql("session_id = ?1"), [session_id])?;
    for sql in [
        "DELETE FROM messages WHERE session_id = ?1",
        "DELETE FROM session_compactions WHERE session_id = ?1",
        "DELETE FROM compaction_edit_backups WHERE session_id = ?1",
        "DELETE FROM session_vars WHERE session_id = ?1",
        "DELETE FROM session_assistant_vars WHERE session_id = ?1",
        "DELETE FROM kaleido_state WHERE session_id = ?1",
        "DELETE FROM kaleido_changelog WHERE session_id = ?1",
    ] {
        tx.execute(sql, [session_id])?;
    }
    Ok(())
}

impl SessionService {
    /// 所有清理步骤同时成功。任一语句失败时回滚消息与伴生状态。
    pub fn clear_messages(&self, session_id: &str) -> Result<(), String> {
        let mut conn = self.db.write();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        clear_in(&tx, session_id).map_err(|e| format!("清空会话失败，原记录已保留。{e}"))?;
        tx.commit().map_err(|e| format!("提交会话清理失败。{e}"))
    }

    pub(crate) fn replace_greeting(
        &self,
        target: GreetingTarget<'_>,
        mvu: Option<(AssistantVars, Value)>,
    ) -> Result<(), GreetingError> {
        use GreetingError::*;
        let GreetingTarget {
            session_id: sid,
            character,
            greetings,
            index,
            expected_count,
            expected_last,
        } = target;
        let content = greetings.get(index).ok_or(Invalid)?;
        let mut conn = self.db.write();
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let (cid,raw):(String,String)=tx.query_row(
            "SELECT s.character_id,c.data_raw FROM sessions s JOIN characters c ON c.id=s.character_id WHERE s.id=?1",
            [sid], |row| Ok((row.get(0)?,row.get(1)?)),
        ).optional()?.ok_or(Missing)?;
        let actual: Value = serde_json::from_str(&raw).map_err(|_| Changed)?;
        if cid != character.id || character.data_raw.as_ref() != Some(&actual) {
            return Err(Changed);
        }
        // 读两条即可区分空会话、仅有开场、已开始的故事，避免扫整段历史。
        {
            let mut stmt=tx.prepare("SELECT id,role,content,extra FROM messages WHERE session_id=?1 ORDER BY id LIMIT 2")?;
            let mut rows = stmt.query([sid])?;
            let mut current = None;
            if let Some(row) = rows.next()? {
                let role: String = row.get(1)?;
                let text: String = row.get(2)?;
                let extra: String = row.get(3)?;
                let fields: serde_json::Map<String, Value> =
                    serde_json::from_str(&extra).map_err(|_| Changed)?;
                if role != "assistant"
                    || !greetings.contains(&text)
                    || fields.get("first_mes") != Some(&Value::Bool(true))
                    || fields
                        .keys()
                        .any(|k| !matches!(k.as_str(), "first_mes" | "ts" | "mvu"))
                {
                    return Err(Changed);
                }
                current = Some(row.get::<_, i64>(0)?);
                if rows.next()?.is_some() {
                    return Err(Changed);
                }
            }
            if expected_count.is_some_and(|n| n != usize::from(current.is_some()))
                || (expected_last.is_some() || expected_count.is_some()) && expected_last != current
            {
                return Err(Changed);
            }
        }
        clear_in(&tx, sid)?;
        let now = now_iso();
        let mut extra = json!({"ts":chrono::Utc::now().timestamp_millis(),"first_mes":true});
        if let Some((vars, snapshot)) = mvu {
            extra["mvu"] = snapshot;
            tx.execute("INSERT INTO session_assistant_vars (session_id,data_raw,updated_at) VALUES (?1,?2,?3)",
                params![sid,vars.to_json(),&now])?;
        }
        tx.execute("INSERT INTO messages (session_id,role,content,extra,created_at) VALUES (?1,'assistant',?2,?3,?4)",
            params![sid,content,extra.to_string(),&now])?;
        tx.execute(
            "UPDATE sessions SET updated_at=?1 WHERE id=?2",
            params![&now, sid],
        )?;
        tx.commit()?;
        Ok(())
    }
}
