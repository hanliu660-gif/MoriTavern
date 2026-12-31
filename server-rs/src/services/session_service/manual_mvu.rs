//! 手动变量操作。楼层按当前会话中的消息 ID 定位，不接受跨会话写入。
use super::{now_iso, params, OptionalExtension, SessionService, Value};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Operation {
    Pin,
    Replay,
    Retry,
}

#[derive(Deserialize)]
pub(crate) struct ManualChange {
    character_id: String,
    latest_id: i64,
    message_id: i64,
    content: String,
    swipe_id: u64,
    operation: Operation,
    /// 预览所依据的本楼状态，未生成快照的楼层为 null。
    expected: Value,
    live: Option<Value>,
    next: Option<Value>,
}

const CONFLICT: &str = "会话或变量已经变化，请重新打开对话核对。";
const INVALID: &str = "这一楼缺少可用的变量快照。";
const WRITE: &str = "变量保存失败，已保留原进度。";

// JS 重新序列化时 8.0 会变为 8。仍需精确比较不同的整数和其他类型。
fn same_state(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) if x.is_f64() != y.is_f64() => x
            .as_f64()
            .is_some_and(|n| n.abs() < 9_007_199_254_740_992.0 && Some(n) == y.as_f64()),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|w| same_state(v, w)))
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(v, w)| same_state(v, w))
        }
        _ => a == b,
    }
}

impl SessionService {
    pub(crate) fn apply_manual_mvu(
        &self,
        sid: &str,
        change: ManualChange,
    ) -> Result<(Value, bool), &'static str> {
        let mut conn = self.db.write();
        let tx = conn.transaction().map_err(|_| WRITE)?;
        let (content, raw, latest, last_role): (String, String, i64, i64) = tx
            .query_row(
                "SELECT m.content, m.extra,
               (SELECT MAX(id) FROM messages WHERE session_id=?1),
               (SELECT MAX(id) FROM messages WHERE session_id=?1 AND role='assistant')
             FROM messages m JOIN sessions s ON m.session_id=s.id
             WHERE m.session_id=?1 AND m.id=?2 AND m.role='assistant' AND s.character_id=?3",
                params![sid, change.message_id, change.character_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .map_err(|_| CONFLICT)?;
        let mut extra: Value = serde_json::from_str(&raw).map_err(|_| INVALID)?;
        super::unpack_mvu(&mut extra).map_err(|_| INVALID)?;
        let current = last_role == change.message_id;
        if !extra.is_object()
            || latest != change.latest_id
            || content != change.content
            || extra["swipe_id"].as_u64().unwrap_or(0) != change.swipe_id
            || !same_state(&extra["mvu"]["stat_data"], &change.expected)
            || matches!(change.operation, Operation::Retry) && !current
        {
            return Err(CONFLICT);
        }
        let update_live = current && !matches!(change.operation, Operation::Pin);
        if update_live {
            let previous: Option<String> = tx
                .query_row(
                    "SELECT data_raw FROM session_assistant_vars WHERE session_id=?1",
                    [sid],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|_| WRITE)?;
            if let Some(previous) = previous {
                let saved: Value = serde_json::from_str(&previous).map_err(|_| INVALID)?;
                // 允许尚未写入会话树的消息快照，但绝不覆盖另一个页面刚写入的进度。
                if !change
                    .live
                    .as_ref()
                    .is_some_and(|live| same_state(live, &saved))
                    && !same_state(&saved, &change.expected)
                {
                    return Err(CONFLICT);
                }
            }
        }
        if matches!(change.operation, Operation::Pin) {
            if !change.expected.is_object() {
                return Err(INVALID);
            }
            extra["mvu"]["snapshot"] = Value::Bool(true);
        } else {
            let next = change
                .next
                .filter(|v| v["stat_data"].is_object())
                .ok_or(INVALID)?;
            if extra["mvu"].is_null() {
                extra["mvu"] = serde_json::json!({});
            }
            let snap = extra["mvu"].as_object_mut().ok_or(INVALID)?;
            for key in [
                "stat_data",
                "display_data",
                "delta_data",
                "schema",
                "initialized_lorebooks",
            ] {
                if let Some(value) = next.get(key) {
                    if !value.is_object() {
                        return Err(INVALID);
                    }
                    snap.insert(key.into(), value.clone());
                }
            }
        }
        let changed = tx
            .execute(
                "UPDATE messages SET extra=?1 WHERE session_id=?2 AND id=?3",
                params![extra.to_string(), sid, change.message_id],
            )
            .map_err(|_| WRITE)?;
        if changed != 1 {
            return Err(CONFLICT);
        }
        let now = now_iso();
        if update_live {
            tx.execute(
                "INSERT OR REPLACE INTO session_assistant_vars(session_id,data_raw,updated_at) VALUES(?1,?2,?3)",
                params![sid,extra["mvu"]["stat_data"].to_string(),now],
            ).map_err(|_| WRITE)?;
        }
        tx.execute(
            "UPDATE sessions SET updated_at=?1 WHERE id=?2",
            params![now, sid],
        )
        .map_err(|_| WRITE)?;
        tx.commit().map_err(|_| WRITE)?;
        Ok((extra["mvu"].take(), update_live))
    }
}
