// 旧版抢救副本仅保存角色列表和聊天记录。不能把该格式当作完整角色卡或数据库。
use crate::api::{app_state::AppState, db_err, json_body::JsonBody, validation};
use crate::models::db::Db;
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
pub(crate) struct RestoreRequest {
    bundle: Value,
    confirm: bool,
}

pub(crate) async fn restore(
    State(state): State<Arc<AppState>>,
    JsonBody(request): JsonBody<RestoreRequest>,
) -> Response {
    let db = state.db.clone();
    match state
        .db_call(move || recover(&db, request.bundle, request.confirm))
        .await
    {
        Ok(Ok(report)) => Json(report).into_response(),
        Ok(Err(message)) => validation(message),
        Err(e) => db_err(&e),
    }
}

#[derive(Deserialize)]
struct Bundle {
    moritavern_rescue_bundle: u32,
    counts: Counts,
    characters: Vec<Card>,
    sessions: Vec<Chat>,
}

#[derive(Deserialize)]
struct Counts {
    characters: usize,
    sessions: usize,
}

// 严格白名单。旧导出只有列表字段，忽略原文件路径、扩展、正则脚本和消息 extra。
#[derive(Deserialize)]
struct Card {
    id: String,
    name: String,
    chara_name: String,
    description: String,
    created_at: String,
    first_mes: Option<String>,
    alternate_greetings: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct Chat {
    id: String,
    character_id: String,
    title: String,
    updated_at: String,
    messages: Vec<Message>,
}

#[derive(Deserialize)]
struct Message {
    id: i64,
    role: String,
    content: String,
}

const INVALID: &str = "旧版内容副本不完整或格式错误。请重新选择原始 JSON 文件。";
const CONFLICT: &str = "本机已有相同编号的角色或会话。请在空库恢复，原数据已保留。";
const DB_FAILED: &str = "无法读写本机数据库，未完成恢复。请检查磁盘空间后重试。";

fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}

fn recover(db: &Db, bundle: Value, confirm: bool) -> Result<Value, &'static str> {
    use crate::parsing::character_derived::compute_derived_json;
    use crate::services::character_service::BUILTIN_SYSTEM_ID;
    use chrono::DateTime;
    use rusqlite::params;
    use std::collections::HashSet;

    let b: Bundle = serde_json::from_value(bundle).map_err(|_| INVALID)?;
    if b.moritavern_rescue_bundle != 1
        || b.counts.characters != b.characters.len()
        || b.counts.sessions != b.sessions.len()
    {
        return Err(INVALID);
    }
    let mut cards = HashSet::new();
    let mut sessions = HashSet::new();
    let mut messages = HashSet::new();
    for c in &b.characters {
        if !safe_id(&c.id)
            || !cards.insert(&c.id)
            || (c.name.trim().is_empty() && c.chara_name.trim().is_empty())
            || DateTime::parse_from_rfc3339(&c.created_at).is_err()
        {
            return Err(INVALID);
        }
    }
    for s in &b.sessions {
        if !safe_id(&s.id)
            || !sessions.insert(&s.id)
            || !cards.contains(&s.character_id)
            || DateTime::parse_from_rfc3339(&s.updated_at).is_err()
        {
            return Err(INVALID);
        }
        for m in &s.messages {
            if m.id <= 0
                || !messages.insert(m.id)
                || !matches!(m.role.as_str(), "user" | "assistant" | "system")
            {
                return Err(INVALID);
            }
        }
    }
    let added = b
        .characters
        .iter()
        .filter(|c| c.id != BUILTIN_SYSTEM_ID)
        .count();
    if added == 0 && b.sessions.is_empty() {
        return Err("副本里没有可以恢复的角色或会话。");
    }

    // 预览只查询。确认时在同一事务内重查冲突，失败由 Transaction 析构回滚。
    let mut conn = db.write();
    let tx = conn.transaction().map_err(|_| DB_FAILED)?;
    for c in &b.characters {
        let exists: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM characters WHERE id = ?1)",
                [&c.id],
                |r| r.get(0),
            )
            .map_err(|_| DB_FAILED)?;
        if c.id == BUILTIN_SYSTEM_ID {
            if !exists
                && b.sessions
                    .iter()
                    .any(|s| s.character_id == BUILTIN_SYSTEM_ID)
            {
                return Err("找不到内置系统助手。请重启应用后重试。");
            }
        } else if exists {
            return Err(CONFLICT);
        }
    }
    for s in &b.sessions {
        let exists: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sessions WHERE id = ?1)",
                [&s.id],
                |r| r.get(0),
            )
            .map_err(|_| DB_FAILED)?;
        if exists {
            return Err(CONFLICT);
        }
    }
    if confirm {
        for c in b.characters.iter().filter(|c| c.id != BUILTIN_SYSTEM_ID) {
            let raw = json!({
                "name":c.chara_name, "description":c.description, "first_mes":c.first_mes.as_deref().unwrap_or_default(),
                "alternate_greetings":c.alternate_greetings.as_deref().unwrap_or_default()
            });
            let stem = crate::parsing::character_card::safe_file_name(&c.name);
            tx.execute(
                "INSERT INTO characters (id, name, chara_name, description, file_path, data_raw, created_at, derived_json)
                 VALUES (?1, ?2, ?3, ?4, '', ?5, ?6, ?7)",
                params![c.id, stem, c.chara_name, c.description, raw.to_string(), c.created_at, compute_derived_json(&raw)],
            ).map_err(|_| DB_FAILED)?;
        }
        let now = crate::models::db::now_iso();
        for s in &b.sessions {
            tx.execute(
                "INSERT INTO sessions (id, character_id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![s.id, s.character_id, s.title, now, s.updated_at],
            ).map_err(|_| DB_FAILED)?;
            let mut insert = tx.prepare_cached(
                "INSERT INTO messages (session_id, role, content, extra, created_at) VALUES (?1, ?2, ?3, '{}', ?4)",
            ).map_err(|_| DB_FAILED)?;
            for m in &s.messages {
                insert
                    .execute(params![s.id, m.role, m.content, now])
                    .map_err(|_| DB_FAILED)?;
            }
        }
        tx.commit().map_err(|_| DB_FAILED)?;
    }
    Ok(
        json!({"characters":added, "sessions":sessions.len(), "messages":messages.len(), "restored":confirm}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::{character_service::CharacterService, session_service::SessionService};
    use crate::utils::test_support::TempDataDir;

    const CARD: &str = "8c161300-5f30-491b-9d4b-f54855c2478d";
    const SESSION: &str = "80dcaac4-e4aa-4d0a-939e-cbe6e770daf0";
    const DATE: &str = "2026-10-31T05:00:09.123Z";

    fn sample() -> Value {
        json!({
            "moritavern_rescue_bundle": 1,
            "counts":{"characters":2,"sessions":1,"world_books":0,"presets":0,"group_chats":0,"regex_scripts":0},
            "characters":[
                {"id":"builtin-system","name":"system","chara_name":"旧内容","description":"旧内容","created_at":DATE},
                {"id":CARD,"name":"example","chara_name":"河岸","description":"地点","created_at":DATE,
                    "file_path":"../../invalid","avatar_path":"/invalid","first_mes":"晴朗","regex_scripts":[{}],
                    "data_raw":{"extensions":{"script":"invalid"}}}
            ],
            "sessions":[{"id":SESSION,"character_id":CARD,"character_name":"河岸","title":"样例","updated_at":DATE,
                "messages":[{"role":"user","content":"河上","extra":{"invalid":true},"id":1},
                            {"role":"assistant","content":"有桥","extra":{},"id":2}]}],
            "world_books":[],"presets_meta":[],"regex_scripts":[],"group_chats":[]
        })
    }

    fn setup() -> (TempDataDir, Arc<Db>, CharacterService, SessionService) {
        let dir = TempDataDir::new("legacy_rescue");
        let db = Arc::new(Db::open(&dir.join("test.db"), &dir).unwrap());
        let characters = CharacterService::new(db.clone(), dir.to_path_buf());
        characters.seed_default_character();
        let sessions = SessionService::new(db.clone());
        (dir, db, characters, sessions)
    }

    #[test]
    fn preview_then_restore_only_safe_fields_and_protect_existing_data() {
        let (_dir, db, characters, sessions) = setup();
        let preview = recover(&db, sample(), false).unwrap();
        assert_eq!(
            preview,
            json!({"characters":1,"sessions":1,"messages":2,"restored":false})
        );
        assert_eq!(characters.list().len(), 1);
        assert!(sessions.list_all().is_empty());
        assert_eq!(recover(&db, sample(), true).unwrap()["restored"], true);
        assert_eq!(
            characters.get("builtin-system").unwrap().chara_name,
            "系统助手"
        );
        let card = characters.get(CARD).unwrap();
        assert_eq!(card.chara_name, "河岸");
        assert_eq!(card.description, "地点");
        assert_eq!(card.first_mes.as_deref(), Some("晴朗"));
        assert!(card.avatar_path.is_none() && card.file_path.is_empty());
        assert!(card.data_raw.unwrap().get("extensions").is_none());
        assert!(card.regex_scripts.unwrap_or_default().is_empty());
        assert_eq!(sessions.get(SESSION).unwrap().character_id, CARD);
        let messages = sessions.get_messages(SESSION);
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].extra, json!({}));
        assert_eq!(messages[0].content, "河上");
        assert_eq!(messages[1].content, "有桥");
        for confirm in [false, true] {
            assert!(recover(&db, sample(), confirm).is_err());
        }
        assert_eq!(sessions.get_messages(SESSION).len(), 2);
    }

    #[test]
    fn rejects_bad_versions_truncation_duplicates_and_broken_references() {
        let (_dir, db, characters, sessions) = setup();
        for (path, invalid) in [
            ("/moritavern_rescue_bundle", json!(2)),
            ("/counts/sessions", json!(0)),
            ("/characters/1/id", json!("builtin-system")),
            ("/sessions/0/id", json!("../bad")),
            ("/sessions/0/character_id", json!(SESSION)),
            ("/sessions/0/messages/1/role", json!("tool")),
            ("/sessions/0/messages/1/id", json!(1)),
            ("/sessions/0/messages/1/content", json!(null)),
            ("/sessions/0/updated_at", json!("??")),
            ("/characters/1/created_at", json!("??")),
        ] {
            let mut bundle = sample();
            *bundle.pointer_mut(path).unwrap() = invalid;
            assert!(recover(&db, bundle, true).is_err(), "{path}");
        }
        assert_eq!(characters.list().len(), 1);
        assert!(sessions.list_all().is_empty());
    }

    #[test]
    fn rechecks_conflict_after_preview_and_rolls_back_mid_write() {
        let (_dir, db, characters, sessions) = setup();
        recover(&db, sample(), false).unwrap();
        db.write().execute_batch("CREATE TRIGGER abort_second BEFORE INSERT ON messages WHEN NEW.role='assistant' BEGIN SELECT RAISE(ABORT, 'test'); END;").unwrap();
        assert!(recover(&db, sample(), true).is_err());
        assert!(characters.get(CARD).is_none());
        assert!(sessions.get(SESSION).is_none());
        db.write().execute("INSERT INTO sessions (id,character_id,title,created_at,updated_at) VALUES (?1,'builtin-system','保留',?2,?2)",rusqlite::params![SESSION,DATE]).unwrap();
        assert!(recover(&db, sample(), true).is_err());
        assert!(characters.get(CARD).is_none());
        assert_eq!(sessions.get(SESSION).unwrap().title, "保留");
    }
}
