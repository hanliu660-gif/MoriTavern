//! 聊天变量的确认写入。旧接口允许读失败回退空树，这里必须区分无记录与读取失败。
use crate::api::app_state::AppState;
use crate::api::{conflict, db_err, err_status, internal, validation};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;

const LIMIT: usize = 256 * 1024;
const MAX_JS_INTEGER: i64 = 9_007_199_254_740_991;

#[derive(Debug, PartialEq)]
enum Failure {
    Invalid,
    Changed,
    Size,
    Storage,
}

impl From<rusqlite::Error> for Failure {
    fn from(_: rusqlite::Error) -> Self {
        Self::Storage
    }
}
impl Failure {
    fn response(self) -> Response {
        match self {
            Self::Invalid => validation("需要有效的角色、会话、助手消息和变量快照"),
            Self::Changed => conflict("会话、末条助手消息或旧变量已变化，请重新查看后确认"),
            Self::Size => err_status(
                "变量快照超过 256 KiB，无法保存",
                StatusCode::PAYLOAD_TOO_LARGE,
            ),
            Self::Storage => internal("无法完整读取或保存会话变量及消息快照"),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Expected {
    character_id: String,
    message_id: i64,
    stat_data: Value,
    display_data: Value,
    #[serde(default, deserialize_with = "super::present")]
    session_data: Option<Value>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    stat_data: Value,
    display_data: Value,
}
struct Change {
    expected: Expected,
    data: Snapshot,
}

fn check_size(value: &impl Serialize) -> Result<(), Failure> {
    if serde_json::to_vec(value)
        .map_err(|_| Failure::Invalid)?
        .len()
        > LIMIT
    {
        Err(Failure::Size)
    } else {
        Ok(())
    }
}

fn check_pair(stat_data: &Value, display_data: &Value) -> Result<(), Failure> {
    if !stat_data.is_object() || !display_data.is_object() {
        return Err(Failure::Invalid);
    }
    #[derive(Serialize)]
    struct Pair<'a> {
        stat_data: &'a Value,
        display_data: &'a Value,
    }
    check_size(&Pair {
        stat_data,
        display_data,
    })
}

impl Change {
    fn parse(expected: Value, data: Value) -> Result<Self, Failure> {
        let expected: Expected = serde_json::from_value(expected).map_err(|_| Failure::Invalid)?;
        let data: Snapshot = serde_json::from_value(data).map_err(|_| Failure::Invalid)?;
        if expected.character_id.trim().is_empty()
            || !(1..=MAX_JS_INTEGER).contains(&expected.message_id)
        {
            return Err(Failure::Invalid);
        }
        check_pair(&expected.stat_data, &expected.display_data)?;
        check_pair(&data.stat_data, &data.display_data)?;
        if let Some(previous) = &expected.session_data {
            if !previous.is_object() {
                return Err(Failure::Invalid);
            }
            check_size(previous)?;
        }
        Ok(Self { expected, data })
    }
}

fn check_session(sid: &str, scope_id: &str) -> bool {
    !sid.trim().is_empty() && (scope_id.is_empty() || scope_id == sid)
}

pub(super) async fn read(state: Arc<AppState>, sid: String, scope_id: String) -> Response {
    if !check_session(&sid, &scope_id) {
        return Failure::Invalid.response();
    }
    match state.db_read(move |conn| Ok(load(conn, &sid))).await {
        Err(e) => db_err(&e),
        Ok(Err(err)) => err.response(),
        Ok(Ok((_, data))) => Json(
            json!({"scope":"chat","scope_id":scope_id,"data":data.unwrap_or_else(||json!({}))}),
        )
        .into_response(),
    }
}

pub(super) async fn write(
    state: Arc<AppState>,
    sid: String,
    scope_id: String,
    expected: Value,
    data: Value,
) -> Response {
    if !check_session(&sid, &scope_id) {
        return Failure::Invalid.response();
    }
    let change = match Change::parse(expected, data) {
        Ok(change) => change,
        Err(err) => return err.response(),
    };
    // 与发起生成、撤销使用同一会话锁。移交给阻塞任务，避免请求提前断开导致中途解锁。
    let Ok(lock) = state.undo.session_lock(&sid).try_lock_owned() else {
        return conflict("该会话正在生成或变更，请稍后重试");
    };
    if crate::api::sessions::is_session_generating(&state, &sid) {
        return conflict("该会话正在生成，请稍后重试");
    }
    match state
        .db_write(move |conn| {
            let _lock = lock;
            Ok(commit(conn, &sid, change))
        })
        .await
    {
        Err(e) => db_err(&e),
        Ok(Err(err)) => err.response(),
        Ok(Ok(())) => Json(json!({"ok":true})).into_response(),
    }
}

fn object(raw: &str) -> Result<Value, Failure> {
    let value: Value = serde_json::from_str(raw).map_err(|_| Failure::Storage)?;
    if !value.is_object() {
        return Err(Failure::Storage);
    }
    Ok(value)
}

// 同一次读取辨别「还没生成变量」和「会话已被替换或删除」。
fn load(conn: &Connection, sid: &str) -> Result<(String, Option<Value>), Failure> {
    let (owner, raw): (String, Option<String>) = conn
        .query_row(
            "SELECT s.character_id, v.data_raw FROM sessions s
           JOIN characters c ON c.id=s.character_id
           LEFT JOIN session_assistant_vars v ON v.session_id=s.id
          WHERE s.id=?1",
            [sid],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?
        .ok_or(Failure::Changed)?;
    let current = raw.as_deref().map(object).transpose()?;
    if let Some(value) = &current {
        check_size(value)?;
    }
    Ok((owner, current))
}

// JS 会把 1.0 再序列化为 1。只接受安全整数范围内这种等值变化，不舍入大型 ID。
fn equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Array(l), Value::Array(r)) => {
            l.len() == r.len() && l.iter().zip(r).all(|(a, b)| equal(a, b))
        }
        (Value::Object(l), Value::Object(r)) => {
            l.len() == r.len() && l.iter().all(|(k, v)| r.get(k).is_some_and(|o| equal(v, o)))
        }
        (Value::Number(l), Value::Number(r)) if l.is_f64() != r.is_f64() => l
            .as_f64()
            .zip(r.as_f64())
            .is_some_and(|(a, b)| a == b && a.abs() <= MAX_JS_INTEGER as f64),
        _ => left == right,
    }
}

fn verify(old: Option<&Value>, expected: &Value) -> Result<(), Failure> {
    match old {
        None if expected.as_object().is_some_and(|v| v.is_empty()) => Ok(()),
        Some(value) if !value.is_object() => Err(Failure::Storage),
        Some(value) if equal(value, expected) => Ok(()),
        _ => Err(Failure::Changed),
    }
}

fn prepare_extra(tx: &Transaction<'_>, sid: &str, expected: &Expected) -> Result<Value, Failure> {
    let (owner, current) = load(tx, sid)?;
    if owner != expected.character_id {
        return Err(Failure::Changed);
    }
    // 会话树可能从较早的消息恢复，不能假定它与末条助手快照相同。
    if let Some(previous) = &expected.session_data {
        verify(current.as_ref(), previous)?;
    } else if current.is_some() {
        verify(current.as_ref(), &expected.stat_data)?;
    }
    let (id, raw): (i64, String) = tx
        .query_row(
            "SELECT id,extra FROM messages WHERE session_id=?1 AND role='assistant' AND id>0
         ORDER BY id DESC LIMIT 1",
            [sid],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?
        .ok_or(Failure::Changed)?;
    if id != expected.message_id {
        return Err(Failure::Changed);
    }
    let mut extra = object(&raw)?;
    crate::models::mvu_archive::unpack_mvu(&mut extra)?;
    let snapshot = extra
        .as_object_mut()
        .ok_or(Failure::Storage)?
        .entry("mvu")
        .or_insert_with(|| json!({}));
    if !snapshot.is_object() {
        return Err(Failure::Storage);
    }
    verify(snapshot.get("stat_data"), &expected.stat_data)?;
    verify(snapshot.get("display_data"), &expected.display_data)?;
    Ok(extra)
}

fn one(n: usize) -> Result<(), Failure> {
    if n != 1 {
        return Err(Failure::Storage);
    }
    Ok(())
}

fn commit(conn: &Connection, sid: &str, change: Change) -> Result<(), Failure> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let Change { expected, data } = change;
    let mut extra = prepare_extra(&tx, sid, &expected)?;
    let raw = data.stat_data.to_string();
    extra["mvu"]["stat_data"] = data.stat_data;
    extra["mvu"]["display_data"] = data.display_data;
    let now = crate::models::db::now_iso();
    one(tx.execute(
        "UPDATE messages SET extra=?1 WHERE id=?2 AND session_id=?3 AND role='assistant'",
        params![extra.to_string(), expected.message_id, sid],
    )?)?;
    one(tx.execute(
        "INSERT INTO session_assistant_vars(session_id,data_raw,updated_at) VALUES(?1,?2,?3)
         ON CONFLICT(session_id) DO UPDATE SET data_raw=excluded.data_raw,updated_at=excluded.updated_at",
        params![sid,raw,now],
    )?)?;
    let mid = expected.message_id.to_string();
    for (scope, scope_id) in [("chat", sid), ("message", mid.as_str())] {
        one(tx.execute(
            "INSERT INTO scope_variables(scope,scope_id,data_raw,updated_at) VALUES(?1,?2,?3,?4)
             ON CONFLICT(scope,scope_id) DO UPDATE SET data_raw=excluded.data_raw,updated_at=excluded.updated_at",
            params![scope,scope_id,raw,now],
        )?)?;
    }
    one(tx.execute(
        "UPDATE sessions SET updated_at=?1 WHERE id=?2 AND character_id=?3",
        params![now, sid, expected.character_id],
    )?)?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn fixture() -> rusqlite::Result<Connection> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(crate::models::db::create_tables_sql())?;
        db.execute_batch(
            "INSERT INTO characters(id,name,chara_name,file_path,data_raw,created_at)
               VALUES('c','c','c','x','{}','t');
             INSERT INTO sessions(id,character_id,title,created_at,updated_at)
               VALUES('s','c','a','t','t'),('other','c','b','t','t');
             INSERT INTO messages(id,session_id,role,content,extra,created_at) VALUES
               (1,'s','assistant','a','{}','t'),
               (2,'s','assistant','b','{\"first_mes\":true,\"mvu\":{\"schema\":{\"v\":1}}}','t'),
               (3,'s','user','c','{}','t'),
               (4,'other','assistant','d','{}','t');
             INSERT INTO scope_variables(scope,scope_id,data_raw,updated_at) VALUES
               ('message','2','{}','t'),('message','4','{\"old\":1}','t');",
        )?;
        Ok(db)
    }
    fn expected() -> Value {
        json!({"characterId":"c","messageId":2,"statData":{},"displayData":{}})
    }
    fn data() -> Value {
        json!({"stat_data":{"hp":5},"display_data":{"hp":"五"}})
    }
    fn save(conn: &Connection, old: Value) -> Result<(), Failure> {
        commit(conn, "s", Change::parse(old, data())?)
    }
    fn message(conn: &Connection) -> Result<Value, Failure> {
        object(
            &conn.query_row("SELECT extra FROM messages WHERE id=2", [], |row| {
                row.get::<_, String>(0)
            })?,
        )
    }

    #[test]
    fn only_latest_real_assistant_is_a_target_and_other_fields_are_preserved() -> TestResult {
        let db = fixture()?;
        for id in [1, 3, 4] {
            let mut other = expected();
            other["messageId"] = json!(id);
            assert_eq!(save(&db, other), Err(Failure::Changed));
        }
        assert_eq!(save(&db, expected()), Ok(()));
        assert_eq!(save(&db, expected()), Err(Failure::Changed));
        assert_eq!(load(&db, "s"), Ok(("c".to_string(), Some(json!({"hp":5})))));
        assert_eq!(load(&db, "other"), Ok(("c".to_string(), None)));
        assert_eq!(
            message(&db),
            Ok(json!({
                "first_mes":true,
                "mvu":{"schema":{"v":1},"stat_data":{"hp":5},"display_data":{"hp":"五"}}
            }))
        );
        let untouched: String = db.query_row(
            "SELECT data_raw FROM scope_variables WHERE scope='message' AND scope_id='4'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(untouched, r#"{"old":1}"#);
        Ok(())
    }

    #[test]
    fn failed_mirror_or_last_session_touch_rolls_back_all_writes() -> TestResult {
        for trigger in [
            "CREATE TEMP TRIGGER fail BEFORE UPDATE ON scope_variables WHEN NEW.scope='message'
               BEGIN SELECT RAISE(ABORT,'test'); END;",
            "CREATE TEMP TRIGGER fail BEFORE UPDATE ON sessions BEGIN SELECT RAISE(IGNORE); END;",
        ] {
            let db = fixture()?;
            let before = message(&db);
            db.execute_batch(trigger)?;
            assert_eq!(save(&db, expected()), Err(Failure::Storage));
            assert_eq!(message(&db), before);
            assert_eq!(load(&db, "s"), Ok(("c".to_string(), None)));
            let changed: i64 = db.query_row(
                "SELECT COUNT(*) FROM scope_variables WHERE updated_at<>'t'",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(changed, 0);
            db.execute_batch("DROP TRIGGER fail;")?;
            assert_eq!(save(&db, expected()), Ok(()));
        }
        Ok(())
    }

    #[test]
    fn malformed_mvu_or_database_data_is_not_interpreted_as_empty() -> TestResult {
        let db = fixture()?;
        for raw in [
            "!",
            "null",
            "[]",
            r#"{"mvu":null}"#,
            r#"{"mvu":{"stat_data":false}}"#,
            r#"{"mvu":{"display_data":[]}}"#,
        ] {
            db.execute("UPDATE messages SET extra=?1 WHERE id=2", [raw])?;
            assert_eq!(save(&db, expected()), Err(Failure::Storage));
        }
        db.execute("UPDATE messages SET extra='{}' WHERE id=2", [])?;
        db.execute("INSERT INTO session_assistant_vars VALUES('s','!','t')", [])?;
        assert_eq!(load(&db, "s"), Err(Failure::Storage));
        assert_eq!(save(&db, expected()), Err(Failure::Storage));
        assert_eq!(message(&db), Ok(json!({})));
        Ok(())
    }

    #[test]
    fn snapshot_and_session_are_compared_independently() -> TestResult {
        let db = fixture()?;
        db.execute(
            "INSERT INTO session_assistant_vars VALUES('s','{\"hp\":4.0}','t')",
            [],
        )?;
        assert_eq!(save(&db, expected()), Err(Failure::Changed));
        let mut old = expected();
        old["sessionData"] = json!({"hp":4});
        db.execute(
            "UPDATE messages SET extra='{\"mvu\":{\"display_data\":{\"hp\":0}}}' WHERE id=2",
            [],
        )?;
        assert_eq!(save(&db, old.clone()), Err(Failure::Changed));
        old["displayData"] = json!({"hp":0});
        assert_eq!(save(&db, old), Ok(()));
        assert!(!equal(
            &json!(9_007_199_254_740_993_i64),
            &json!(9_007_199_254_740_992.0)
        ));
        Ok(())
    }

    #[test]
    fn arguments_and_utf8_size_are_checked_before_writes() {
        for (key, invalid) in [
            ("characterId", json!(" ")),
            ("messageId", json!(0)),
            ("messageId", json!(MAX_JS_INTEGER + 1)),
            ("statData", Value::Null),
            ("displayData", json!([])),
            ("sessionData", Value::Null),
            ("additional", json!({})),
        ] {
            let mut old = expected();
            old[key] = invalid;
            assert!(matches!(Change::parse(old, data()), Err(Failure::Invalid)));
        }
        let large = json!({"value":"字".repeat(LIMIT/3)});
        for key in ["statData", "displayData", "sessionData"] {
            let mut old = expected();
            old[key] = large.clone();
            assert!(matches!(Change::parse(old, data()), Err(Failure::Size)));
        }
        let mut next = data();
        next["stat_data"] = large;
        assert!(matches!(
            Change::parse(expected(), next),
            Err(Failure::Size)
        ));
        assert!(matches!(
            Change::parse(expected(), json!({"stat_data":{}})),
            Err(Failure::Invalid)
        ));
        assert!(!check_session("ss", "other"));
    }
}
