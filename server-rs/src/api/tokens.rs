// Token 计数路由:/api/token/count + /api/token/session-total + /api/token/global-total
use crate::api::app_state::AppState;
use crate::api::{db_err, err_status, internal, validation};
use crate::models::types::LlmMessage;
use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
pub struct TokenCountBody {
    #[serde(default)]
    pub messages: Vec<LlmMessage>,
    #[serde(default)]
    pub history: Option<HistoryCount>,
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Deserialize)]
pub struct HistoryCount {
    session_id: String,
    snapshot: String,
}

/// 仅作同一进程内的版本比较。即使末条 id 和总数未变，也要识别中间的原文编辑或换序。
pub(super) fn history_stamp<'a>(
    sid: &str,
    texts: impl Iterator<Item = (&'a str, &'a str)>,
) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    sid.hash(&mut hash);
    for pair in texts {
        pair.hash(&mut hash);
    }
    format!("{:016x}", hash.finish())
}

fn count_snapshot(state: &AppState, request: HistoryCount, model: &str) -> Response {
    let sid = &request.session_id;
    let rows = match state.sessions.count_texts(sid) {
        Ok(rows) => rows,
        Err(e) => return db_err(&e),
    };
    if rows.is_empty()
        || history_stamp(
            sid,
            rows.iter()
                .map(|(role, text)| (role.as_str(), text.as_str())),
        ) != request.snapshot
    {
        return err_status("计数时历史记录已变化", axum::http::StatusCode::CONFLICT);
    }
    // 读连接在分词前归还。MessageRecord 在顶层只提供 role 和 content，
    // 有推理、工具调用或本地编辑的输入始终走原有 messages 请求。
    let messages: Vec<_> = rows
        .into_iter()
        .map(|(role, content)| LlmMessage {
            role,
            content,
            ..LlmMessage::plain("", "")
        })
        .collect();
    let total = state
        .token_service
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .count_message_tokens(&messages, model);
    Json(json!({ "total": total, "model": model })).into_response()
}

pub async fn count(
    State(state): State<Arc<AppState>>,
    Json(body): Json<TokenCountBody>,
) -> Response {
    if let Some(history) = body.history {
        if !body.messages.is_empty()
            || history.session_id.trim().is_empty()
            || history.snapshot.len() != 16
            || !history.snapshot.bytes().all(|v| v.is_ascii_hexdigit())
        {
            return validation("历史计数参数不正确");
        }
        let model = body.model.unwrap_or_else(|| state.engine.model());
        let reader = Arc::clone(&state);
        return match state
            .db_call(move || count_snapshot(&reader, history, &model))
            .await
        {
            Ok(response) => response,
            Err(e) => db_err(&e),
        };
    }
    if body.messages.is_empty() {
        return validation("缺少 messages 数组");
    }
    let model = body.model.unwrap_or_else(|| state.engine.model());
    let total = {
        let mut ts = state
            .token_service
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        ts.count_message_tokens(&body.messages, &model)
    };
    Json(json!({ "total": total, "model": model })).into_response()
}

#[derive(Deserialize)]
pub struct SessionTotalQuery {
    pub session_id: String,
}

/// GET /api/token/session-total?session_id=xxx:返回当前会话累计 token
pub async fn session_total(
    State(state): State<Arc<AppState>>,
    Query(q): Query<SessionTotalQuery>,
) -> Response {
    let conn = match state.db.read() {
        Ok(c) => c,
        Err(e) => return internal(e),
    };
    let row: Option<(i64, i64, i64)> = conn
        .query_row(
            "SELECT total_prompt, total_completion, total_tokens FROM session_usage WHERE session_id = ?1",
            [&q.session_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();
    match row {
        Some((p, c, t)) => Json(json!({
            "session_id": q.session_id,
            "total_prompt": p,
            "total_completion": c,
            "total_tokens": t,
        }))
        .into_response(),
        None => Json(json!({
            "session_id": q.session_id,
            "total_prompt": 0,
            "total_completion": 0,
            "total_tokens": 0,
        }))
        .into_response(),
    }
}

/// GET /api/token/global-total:返回全局累计 token
pub async fn global_total(State(state): State<Arc<AppState>>) -> Response {
    let conn = match state.db.read() {
        Ok(c) => c,
        Err(e) => return internal(e),
    };
    let row: Option<(i64, i64, i64)> = conn
        .query_row(
            "SELECT total_prompt, total_completion, total_tokens FROM global_usage WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();
    match row {
        Some((p, c, t)) => Json(json!({
            "total_prompt": p,
            "total_completion": c,
            "total_tokens": t,
        }))
        .into_response(),
        None => Json(json!({
            "total_prompt": 0,
            "total_completion": 0,
            "total_tokens": 0,
        }))
        .into_response(),
    }
}
